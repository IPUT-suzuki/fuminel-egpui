//! What Undo and Redo of a page go back and forth through: whole rows, before and after each edit.

use std::ops::Range;

use super::content::Block;
use super::page::Selection;

/// The most steps kept: the oldest go first.
const STEPS: usize = 1000;

/// One edit: the rows `removed`, which were at `at`, gave way to `inserted`.
#[derive(Clone, Debug)]
pub(super) struct Step {
    pub at: usize,
    pub removed: Vec<Block>,
    pub inserted: Vec<Block>,
    /// What was selected before and after it. The rows are counted from `at`.
    pub before: Selection,
    pub after: Selection,
}

impl Step {
    fn reversed(self) -> Self {
        Self {
            at: self.at,
            removed: self.inserted,
            inserted: self.removed,
            before: self.after,
            after: self.before,
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Step>,
    /// The steps taken back, each as the edit that did so.
    redo: Vec<Step>,
}

impl History {
    /// Takes in an edit of the user's. With `join`, it is one step with the edit before it, if that made the rows it
    /// is of.
    pub fn record(&mut self, step: Step, join: bool) {
        self.redo.clear();
        if join
            && let Some(last) = self.undo.last_mut()
            && last.at == step.at
            && last.inserted == step.removed
        {
            last.inserted = step.inserted;
            last.after = step.after;
            return;
        }
        if self.undo.len() == STEPS {
            self.undo.remove(0);
        }
        self.undo.push(step);
    }

    /// Takes in an edit that is not the user's own: `new` rows came in place of `range`. Undo leaves it alone. The steps
    /// that changed the same rows, and those before them, cannot be taken back any more.
    pub fn record_foreign(&mut self, range: Range<usize>, new: usize) {
        for steps in [&mut self.undo, &mut self.redo] {
            // From the last step back, `range` is where the edit would have been before that step.
            let mut range = range.clone();
            let mut kept = steps.len();
            for step in steps.iter_mut().rev() {
                let end = step.at + step.inserted.len();
                if range.end <= step.at {
                    step.at = step.at - range.len() + new;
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
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The edit that takes the last step back, to be made to the page.
    pub fn undo(&mut self) -> Option<&Step> {
        let step = self.undo.pop()?.reversed();
        self.redo.push(step);
        self.redo.last()
    }

    /// The edit that makes the step last taken back again.
    pub fn redo(&mut self) -> Option<&Step> {
        let step = self.redo.pop()?.reversed();
        self.undo.push(step);
        self.undo.last()
    }
}
