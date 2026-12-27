//! What Undo and Redo of a text field go back and forth through.

use std::ops::Range;

/// The most steps kept: the oldest go first.
const STEPS: usize = 1000;

/// The smallest part of `before`, and of `after`, that tells them apart, or `None` when they are the same.
pub(crate) fn difference(before: &str, after: &str) -> Option<(Range<usize>, Range<usize>)> {
    let head = before.bytes().zip(after.bytes()).take_while(|(a, b)| a == b).count();
    if head == before.len() && head == after.len() {
        return None;
    }
    let head = before.floor_char_boundary(head).min(after.floor_char_boundary(head));
    let (old, new) = (&before[head..], &after[head..]);
    let mut tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    Some((head..before.len() - tail, head..after.len() - tail))
}

/// Whether a run of typing that made `text` ends with it: after a space, a line break or a mark that ends a phrase.
pub(crate) fn ends_phrase(text: &str) -> bool {
    text.ends_with(|c: char| c.is_whitespace() || "、。，．,.！？!?」』".contains(c))
}

/// One replacement in a text: `removed`, which was at `at`, gave way to `inserted`. Offsets are UTF-8 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
}

impl Edit {
    /// The smallest replacement that makes `after` of `before`, or `None` when they are the same.
    fn between(before: &str, after: &str) -> Option<Self> {
        let (old, new) = difference(before, after)?;
        Some(Self {
            at: old.start,
            removed: before[old].to_owned(),
            inserted: after[new].to_owned(),
        })
    }

    fn reversed(self) -> Self {
        Self {
            at: self.at,
            removed: self.inserted,
            inserted: self.removed,
        }
    }

    /// Takes in `next`, made right after this one, when a user thinks of the two as one: typing on, or deleting on,
    /// one character at a time. A run of typing ends after a space, a line break or a mark that ends a phrase.
    fn absorb(&mut self, next: &Self) -> bool {
        let one = |text: &str| text.chars().nth(1).is_none();
        if self.removed.is_empty() && next.removed.is_empty() {
            let ended = ends_phrase(&self.inserted);
            if one(&next.inserted) && next.at == self.at + self.inserted.len() && !ended && next.inserted != "\n" {
                self.inserted.push_str(&next.inserted);
                return true;
            }
        } else if self.inserted.is_empty() && next.inserted.is_empty() && one(&next.removed) && next.removed != "\n" {
            if next.at + next.removed.len() == self.at {
                self.at = next.at;
                self.removed.insert_str(0, &next.removed);
                return true;
            }
            if next.at == self.at {
                self.removed.push_str(&next.removed);
                return true;
            }
        }
        false
    }
}

/// The edits of a text that Undo takes back and Redo makes again. It keeps a copy of the text it last saw and finds
/// each edit by comparing: tell it the text after every edit with [`record`](Self::record), once a composition is
/// committed and not while it goes on.
///
/// [`TextInput`](crate::TextInput) has one of its own. A field drawn by hand can use one too.
#[derive(Debug, Clone, Default)]
pub struct TextHistory {
    text: String,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Whether the next edit starts a step of its own even if it goes on where the last one ended.
    apart: bool,
    restored: bool,
}

impl TextHistory {
    /// The history of a text not edited yet.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// The text as the history last saw it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Takes in what the user's edit made of the text.
    pub fn record(&mut self, text: &str) {
        let Some(edit) = Edit::between(&self.text, text) else {
            return;
        };
        self.text.clear();
        self.text.push_str(text);
        self.redo.clear();
        self.restored = false;
        let apart = std::mem::take(&mut self.apart);
        if !apart && self.undo.last_mut().is_some_and(|last| last.absorb(&edit)) {
            return;
        }
        if self.undo.len() == STEPS {
            self.undo.remove(0);
        }
        self.undo.push(edit);
    }

    /// Ends the step being made: the cursor went elsewhere.
    pub fn end_step(&mut self) {
        self.apart = true;
    }

    /// Takes in an edit that is not the user's own, such as one that came from another device: Undo leaves it alone.
    /// The steps that changed the same place, and those before them, cannot be taken back any more.
    pub fn record_foreign(&mut self, range: Range<usize>, new: &str) {
        self.text.replace_range(range.clone(), new);
        for steps in [&mut self.undo, &mut self.redo] {
            // From the last step back, `range` is where the edit would have been before that step.
            let mut range = range.clone();
            let mut kept = steps.len();
            for step in steps.iter_mut().rev() {
                let end = step.at + step.inserted.len();
                if range.end <= step.at {
                    step.at = step.at - range.len() + new.len();
                } else if range.start >= end {
                    let back = |at: usize| at - step.inserted.len() + step.removed.len();
                    range = back(range.start)..back(range.end);
                } else {
                    break;
                }
                kept -= 1;
            }
            steps.drain(..kept);
        }
        self.apart = true;
    }

    /// Whether there is a step to take back.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is a step to make again.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Whether the user's last edit was an Undo or a Redo, so that what is in the text now was typed before.
    pub fn is_restored(&self) -> bool {
        self.restored
    }

    /// Takes the last step back. Gives what to select: what came back, or the place of what went.
    pub fn undo(&mut self) -> Option<Range<usize>> {
        let edit = self.undo.pop()?.reversed();
        let selection = self.apply(&edit);
        self.redo.push(edit);
        Some(selection)
    }

    /// Makes the step last taken back again, giving what to select.
    pub fn redo(&mut self) -> Option<Range<usize>> {
        let edit = self.redo.pop()?.reversed();
        let end = self.apply(&edit).end;
        self.undo.push(edit);
        Some(end..end)
    }

    fn apply(&mut self, edit: &Edit) -> Range<usize> {
        self.apart = true;
        self.restored = true;
        self.text
            .replace_range(edit.at..edit.at + edit.removed.len(), &edit.inserted);
        edit.at..edit.at + edit.inserted.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(texts: &[&str]) -> TextHistory {
        let mut history = TextHistory::new("");
        for text in texts {
            history.record(text);
        }
        history
    }

    #[test]
    fn typing_on_is_one_step_up_to_the_end_of_a_phrase() {
        let mut history = typed(&["a", "ab", "ab。", "ab。c", "ab。cd"]);
        assert_eq!(history.undo(), Some(5..5));
        assert_eq!(history.text(), "ab。");
        history.undo();
        assert_eq!((history.text(), history.can_undo()), ("", false));
        history.redo();
        assert_eq!(history.text(), "ab。");
        assert_eq!(history.redo(), Some(7..7));
        assert_eq!((history.text(), history.can_redo()), ("ab。cd", false));
        assert!(history.is_restored());
        history.record("ab。cde");
        assert!(!history.is_restored());
    }

    #[test]
    fn what_the_ime_commits_is_a_step_of_its_own() {
        let mut history = typed(&["海が", "海が光る"]);
        history.undo();
        assert_eq!(history.text(), "海が");
    }

    #[test]
    fn deleting_on_is_one_step_and_comes_back_selected() {
        let mut history = TextHistory::new("海が光る");
        for text in ["海が光", "海が", "海"] {
            history.record(text);
        }
        assert_eq!(history.undo(), Some(3..12));
        assert_eq!(history.text(), "海が光る");
    }

    #[test]
    fn a_new_edit_forgets_what_was_taken_back() {
        let mut history = typed(&["a", "a\n"]);
        history.undo();
        history.record("ab");
        assert!(!history.can_redo());
        history.undo();
        assert_eq!(history.text(), "a");
    }

    #[test]
    fn characters_that_share_bytes_are_not_cut() {
        // 「あ」 and 「い」 share their first two bytes, 「あ」 and 「ア」's neighbors their last.
        for (before, after) in [("あ", "い"), ("xあy", "xいy"), ("ああ", "あああ"), ("🍎", "🍏")] {
            let mut history = TextHistory::new(before);
            history.record(after);
            history.undo();
            assert_eq!(history.text(), before);
            history.redo();
            assert_eq!(history.text(), after);
        }
    }

    #[test]
    fn an_edit_from_elsewhere_stays_and_moves_the_steps_after_it() {
        let mut history = TextHistory::new("one\ntwo\n");
        history.record("one\ntwo\nthree");
        history.record_foreign(0..3, "first");
        assert_eq!(history.text(), "first\ntwo\nthree");
        history.undo();
        assert_eq!(history.text(), "first\ntwo\n");
        history.record_foreign(6..9, "2");
        history.redo();
        assert_eq!(history.text(), "first\n2\nthree");
    }

    #[test]
    fn an_edit_from_elsewhere_in_the_same_place_ends_what_can_be_taken_back() {
        let mut history = TextHistory::new("one\n");
        history.record("one!\n");
        history.end_step();
        history.record("one!\ntwo");
        history.record_foreign(2..4, "E");
        assert!(history.undo().is_some());
        assert_eq!((history.text(), history.can_undo()), ("onE\n", false));
    }

    /// Any mix of edits, foreign ones, undos and redos leaves the history's own copy in step, and taking everything
    /// back leaves only what came from elsewhere.
    #[test]
    fn any_mix_of_edits_stays_in_step() {
        let mut seed = 7_u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % below
        };
        let pieces = ["", "a", "海", "。", "\n", "光る海", "🍎"];
        for _ in 0..300 {
            let mut history = TextHistory::new("海が光る。\n空は青い。");
            for _ in 0..40 {
                let mut text = history.text().to_owned();
                let a = text.floor_char_boundary(random(text.len() + 1));
                let b = text.floor_char_boundary((a + random(8)).min(text.len()));
                let piece = pieces[random(pieces.len())];
                match random(6) {
                    0 => drop(history.undo()),
                    1 => drop(history.redo()),
                    2 => history.record_foreign(a..b, piece),
                    _ => {
                        text.replace_range(a..b, piece);
                        history.record(&text);
                        assert_eq!(history.text(), text);
                    }
                }
            }
            let end = history.text().to_owned();
            let mut steps = 0;
            while history.undo().is_some() {
                steps += 1;
            }
            // What was already taken back is not made again.
            for _ in 0..steps {
                history.redo();
            }
            assert_eq!(history.text(), end);
        }
    }
}
