//! The text of a field and what editing does to it, apart from drawing: what `gpui::EntityInputHandler` needs of a
//! field, in the UTF-16 offsets the platform's IME speaks.
//!
//! Adapted from Gasho.GPUI's `text_edit.rs` (4rtofl, MPL-2.0).

use std::{
    cell::{Cell, OnceCell},
    ops::Range,
};

use crate::ruby::{self, Shown};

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
    /// Whether the signs of ruby and dots are hidden. The IME is then told only of what is seen.
    ruby: bool,
    /// What is seen of the text, until it or what is composed changes.
    shown: OnceCell<Shown>,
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

    pub fn set_ruby(&mut self, ruby: bool) {
        self.ruby = ruby;
        self.reread();
    }

    pub fn has_ruby(&self) -> bool {
        self.ruby
    }

    /// What is seen of a text with ruby. `None` if all of it is.
    pub fn shown(&self) -> Option<&Shown> {
        let shown = || Shown::new(&self.text, self.marked_range.as_ref());
        self.ruby.then(|| self.shown.get_or_init(shown))
    }

    /// Forgets what is seen, after the text or what is composed changed.
    fn reread(&mut self) {
        if self.ruby {
            self.shown.take();
            self.last_place.take();
        }
    }

    fn visible(&self) -> &str {
        self.shown().map_or(&self.text, Shown::text)
    }

    fn to_visible(&self, offset: usize) -> usize {
        self.shown().map_or(offset, |shown| shown.to_shown(offset))
    }

    fn to_whole(&self, offset: usize) -> usize {
        self.shown().map_or(offset, |shown| shown.to_text(offset))
    }

    /// Where `step` leads from `offset` in what is seen.
    fn walk(&self, offset: usize, step: impl Fn(&str, usize) -> usize) -> usize {
        self.to_whole(step(self.visible(), self.to_visible(offset)))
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
        self.to_whole(self.place(|at| at.utf16 > offset).utf8)
    }

    /// The UTF-16 offset of a UTF-8 one: back to the start of the character it falls in, and to the end past it.
    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        let offset = self.to_visible(offset);
        self.place(|at| at.utf8 > offset).utf16
    }

    /// The last character boundary of what is seen that is not `past` what is looked for.
    fn place(&self, past: impl Fn(Place) -> bool) -> Place {
        let text = self.visible();
        let mut at = self.last_place.get();
        for c in text[..at.utf8].chars().rev() {
            if !past(at) {
                break;
            }
            at.utf8 -= c.len_utf8();
            at.utf16 -= c.len_utf16();
        }
        for c in text[at.utf8..].chars() {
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
        if !self.ruby && self.last_place.get().utf8 > range.start {
            self.place(|at| at.utf8 > range.start);
        }
        self.text.replace_range(range, new);
        self.reread();
    }

    /// Edits the text as the user does, keeping the marks of ruby whole. Gives back where `new` is.
    fn put(&mut self, range: Range<usize>, new: &str) -> Range<usize> {
        if !self.ruby {
            let put = range.start..range.start + new.len();
            self.splice(range, new);
            return put;
        }
        let edit = ruby::edit(&self.text, range, new);
        self.splice(edit.range, &edit.new);
        edit.put
    }

    fn mark(&mut self, marked: Option<Range<usize>>) {
        self.marked_range = marked;
        self.reread();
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
        let seen = self.to_visible(range.start)..self.to_visible(range.end);
        (self.visible()[seen].to_owned(), actual)
    }

    /// Puts `new_text` in place of the UTF-16 range, or of the text being composed, or of the selection, and ends
    /// the composition: what the IME commits and what is typed.
    pub fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str) {
        let range = self.target(range_utf16);
        let new_text = self.limit(&range, &self.clean(new_text));
        let put = self.put(range, &new_text);
        self.collapse(put.end);
        self.mark(None);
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
        let put = self.put(range, &new_text);
        let start = put.start;
        self.mark((!new_text.is_empty()).then_some(put));
        let within = |offset: usize| start + from_utf16(&new_text, offset);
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
            self.reread();
            if self.max_length.is_none() {
                return self.collapse(self.cursor());
            }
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
        self.go(self.walk(self.cursor(), previous_word_start), extend);
    }

    /// To the end of the word after the cursor.
    pub fn move_word_right(&mut self, extend: bool) {
        self.go(self.walk(self.cursor(), next_word_end), extend);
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
        let offset = self.to_visible(offset.min(self.text.len()));
        if let Some(word) = word_at(self.visible(), offset) {
            self.selected_range = self.to_whole(word.start)..self.to_whole(word.end);
            self.selection_reversed = false;
        }
    }

    /// Selects what a finger held at a UTF-8 offset does.
    pub fn select_run_at(&mut self, offset: usize) {
        let run = script_run_at(self.visible(), self.to_visible(offset.min(self.text.len())));
        self.selected_range = self.to_whole(run.start)..self.to_whole(run.end);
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
            self.go(self.walk(self.cursor(), previous_word_start), true);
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
            self.go(self.walk(self.cursor(), next_word_end), true);
        }
        self.insert("");
    }

    /// The selection's text, if anything is selected.
    pub fn selected_text(&self) -> Option<&str> {
        (!self.selected_range.is_empty()).then(|| &self.text[self.selected_range.clone()])
    }

    /// What copying takes: with ruby, whole marks.
    pub fn copied_text(&self) -> Option<String> {
        let text = self.selected_text()?;
        Some(match self.ruby {
            true => ruby::copied(&self.text, self.selected_range.clone()),
            false => text.to_owned(),
        })
    }

    /// Deletes the selection, giving back its text.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.copied_text()?;
        self.insert("");
        Some(text)
    }

    /// Puts `text` in place of the selection, the cursor after it, as much of it as the maximum length leaves room
    /// for. A line break stays only in a multiline buffer.
    pub fn insert(&mut self, text: &str) {
        let range = self.selected_range.clone();
        let text = self.limit(&range, &self.clean(text));
        let put = self.put(range, &text);
        self.collapse(put.end);
        self.mark(None);
    }

    /// Replaces the whole text, the cursor at its end. The maximum length does not cut it, as setting an
    /// `<input>`'s value does not.
    pub fn set_text(&mut self, text: &str) {
        self.text = self.clean(text);
        self.last_place.take();
        self.collapse(self.text.len());
        self.mark(None);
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

    /// Puts `new` in place of `range` as it is, with its signs, and selects it or puts the cursor after it.
    pub fn replace(&mut self, range: Range<usize>, new: &str, select: bool) {
        self.mark(None);
        let end = range.start + new.len();
        let start = if select { range.start } else { end };
        self.splice(range, new);
        self.selected_range = start..end;
        self.selection_reversed = false;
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
        self.walk(offset, |text, at| {
            text[..at].char_indices().next_back().map_or(0, |(at, _)| at)
        })
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.walk(offset, |text, at| {
            let next = text[at..].chars().next();
            next.map_or(text.len(), |c| at + c.len_utf8())
        })
    }
}

/// The UTF-8 offset in `text` of a UTF-16 one: back to the start of the character it falls in, and to the end past it.
pub(crate) fn from_utf16(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (at, c) in text.char_indices() {
        utf16 += c.len_utf16();
        if utf16 > offset {
            return at;
        }
    }
    text.len()
}

/// Back over the spaces and marks before `offset`, then over the word before them.
pub(crate) fn previous_word_start(text: &str, offset: usize) -> usize {
    let mut at = offset;
    let mut in_word = false;
    while let Some((start, c)) = text[..at].char_indices().next_back() {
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
pub(crate) fn next_word_end(text: &str, offset: usize) -> usize {
    let mut at = offset;
    let mut in_word = false;
    for c in text[offset..].chars() {
        let word = char_class(c) == CharClass::Word;
        if in_word && !word {
            break;
        }
        in_word |= word;
        at += c.len_utf8();
    }
    at
}

/// The word at `offset`, or the run of spaces or marks there. At the end of the text, the one before it.
pub(crate) fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let (before, after) = text.split_at(offset);
    let class = char_class(after.chars().next().or_else(|| before.chars().next_back())?);
    let same = |c: char| char_class(c) == class;
    let start = before.trim_end_matches(same).len();
    let end = text.len() - after.trim_start_matches(same).len();
    Some(start..end)
}

/// The letters of one script around `offset`, which a finger held on them selects: Japanese has no spaces, and a word
/// mostly ends where its kanji or its katakana do.
pub fn script_run_at(text: &str, offset: usize) -> Range<usize> {
    let script = |c: char| match c {
        '々' | '〆' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}' => 1,
        'ぁ'..='ゟ' => 2,
        'ァ'..='ヺ' | 'ー'..='ヿ' => 3,
        c if char_class(c) == CharClass::Word => 4,
        '\n' => 5,
        c if c.is_whitespace() => 6,
        _ => 7,
    };
    let (before, after) = text.split_at(offset);
    let here = after.chars().next().filter(|&c| c != '\n');
    let Some(here) = here.or_else(|| before.chars().next_back().filter(|&c| c != '\n')) else {
        return offset..offset;
    };
    let same = |c: char| script(c) == script(here);
    before.trim_end_matches(same).len()..text.len() - after.trim_start_matches(same).len()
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

    // The IME and the keys know only what is seen, and an edit leaves no sign of ruby without its others.
    #[test]
    fn the_signs_of_ruby_are_passed_over() {
        let mut buffer = TextBuffer::new(true);
        buffer.set_ruby(true);
        buffer.set_text("青い｜漢字《かんじ》だ");
        let end = buffer.offset_to_utf16(buffer.text().len());
        assert_eq!(end, 5);
        assert_eq!(buffer.text_for_range(&(1..5)), ("い漢字だ".into(), 1..5));
        buffer.move_left(false);
        buffer.move_left(false);
        assert_eq!(buffer.offset_to_utf16(buffer.cursor()), 3);
        buffer.backspace();
        assert_eq!(buffer.text(), "青い｜字《かんじ》だ");
        buffer.select_word_at(0);
        assert_eq!(buffer.copied_text().unwrap(), "青い｜字《かんじ》だ");
        // Composed in the middle of a word, and over it.
        buffer.set_text("｜漢字《かんじ》");
        buffer.replace_and_mark_text_in_range(Some(1..1), "の", None);
        assert_eq!(buffer.text(), "｜漢の字《かんじ》");
        assert_eq!(buffer.range_to_utf16(&buffer.marked_range().unwrap()), 1..2);
        buffer.replace_text_in_range(None, "が");
        assert_eq!(buffer.text(), "｜漢が字《かんじ》");
        buffer.replace_text_in_range(Some(0..3), "海");
        assert_eq!(buffer.text(), "海");
        // A sign the IME has not committed yet changes nothing it was told.
        buffer.set_text("｜漢字《かんじ");
        buffer.replace_and_mark_text_in_range(None, "》", None);
        assert_eq!(buffer.offset_to_utf16(buffer.text().len()), 8);
        buffer.unmark_text();
        assert_eq!(buffer.offset_to_utf16(buffer.cursor()), 2);
    }

    #[test]
    fn a_held_finger_takes_the_letters_of_one_script() {
        let text = "朝の港には\nカバーa1。";
        let at = |part: &str| &text[script_run_at(text, text.find(part).unwrap())];
        assert_eq!(
            [at("朝"), at("港"), at("は"), at("バ"), at("1")],
            ["朝", "港", "には", "カバー", "a1"]
        );
        assert_eq!(&text[script_run_at(text, text.find('\n').unwrap())], "には");
        assert_eq!(script_run_at("", 0), 0..0);
    }
}
