//! Buffer-local history. The cursor in the deque separates undo from redo.

use super::{Buffer, Caret, Change, EditRange, Splice};
use std::collections::VecDeque;

const MAX_STEPS: usize = 100;

#[derive(Default)]
pub(super) struct History {
    steps: VecDeque<Step>,
    applied: usize,
    revision: u64,
    traversals: u64,
}

/// Two undo steps may cancel one another's text changes. A view must still
/// start a fresh Insert group if the history moved while it was idle.
#[derive(PartialEq, Eq)]
pub(super) struct Stamp {
    buffer: uuid::Uuid,
    revision: u64,
    traversals: u64,
}

struct Step {
    edit: Splice,
    // Rebase other views through each part of a batch, including on undo.
    ranges: Vec<EditRange>,
    before: Caret,
    after: Caret,
}

impl Splice {
    pub(super) fn revert_in(&self, text: &mut String, offset: usize) {
        let start = self.start - offset;
        text.replace_range(start..start + self.inserted.len(), &self.removed);
    }

    /// Compose two successive edits, given the document after both.
    fn append(&mut self, next: &Self, text: &str) {
        let end = self.start + self.inserted.len();
        let next_end = next.start + next.removed.len();
        if self.start <= next.start && next_end <= end {
            // Typing and backspacing in the inserted run need no copies of
            // the unchanged document, even when the new grapheme spans edits.
            self.inserted.replace_range(
                next.start - self.start..next_end - self.start,
                &next.inserted,
            );
            return;
        }

        // Include any intervening bytes and undo both splices in this window
        // to recover the original text. All offsets are UTF-8 boundaries.
        let start = self.start.min(next.start);
        let final_end = end.max(next_end) - next.removed.len() + next.inserted.len();
        let inserted = &text[start..final_end];
        let mut removed = inserted.to_owned();
        next.revert_in(&mut removed, start);
        self.revert_in(&mut removed, start);
        *self = Self {
            start,
            removed,
            inserted: inserted.to_owned(),
        };
    }
}

impl History {
    fn sync(&mut self, revision: u64) {
        // A direct buffer edit or reversal bypassed the command history.
        // Old byte ranges are no longer safe to replay.
        if self.revision != revision {
            self.steps.clear();
            self.applied = 0;
            self.revision = revision;
        }
    }

    fn next(&mut self, redo: bool) -> Option<&Step> {
        if redo {
            let step = self.steps.get(self.applied)?;
            self.applied += 1;
            Some(step)
        } else {
            self.applied = self.applied.checked_sub(1)?;
            self.steps.get(self.applied)
        }
    }
}

impl Buffer {
    pub(super) fn stamp(&self) -> Stamp {
        Stamp {
            buffer: self.id,
            revision: self.revision,
            traversals: self.history.traversals,
        }
    }

    /// Return whether this step still exists for subsequent Insert keys.
    pub(super) fn remember(
        &mut self,
        change: &Change,
        before: Caret,
        after: Caret,
        extend: bool,
    ) -> bool {
        let history = &mut self.history;
        history.sync(change.id - 1);
        history.steps.truncate(history.applied);
        history.revision = self.revision;
        if extend && let Some(step) = history.steps.back_mut() {
            step.edit.append(&change.splice, &self.text);
            step.after = after;
            if step.edit.removed == step.edit.inserted {
                history.steps.pop_back();
                history.applied -= 1;
                return false;
            }
            return true;
        }
        history.steps.push_back(Step {
            edit: change.splice.clone(),
            ranges: change.steps.clone(),
            before,
            after,
        });
        if history.steps.len() > MAX_STEPS {
            history.steps.pop_front();
        }
        history.applied = history.steps.len();
        true
    }

    pub(super) fn traverse(
        &mut self,
        caret: &mut Caret,
        redo: bool,
        count: usize,
    ) -> Option<Change> {
        self.history.sync(self.revision);
        let before = *caret;
        let mut combined: Option<Splice> = None;
        let mut steps = Vec::new();
        for _ in 0..count {
            let Some(step) = self.history.next(redo) else {
                break;
            };
            let mut edit = step.edit.clone();
            if !redo {
                std::mem::swap(&mut edit.inserted, &mut edit.removed);
            }
            if !step.ranges.is_empty() {
                if redo {
                    steps.extend_from_slice(&step.ranges);
                } else {
                    steps.extend(step.ranges.iter().rev().map(|range| EditRange {
                        start: range.start,
                        old_end: range.new_end,
                        new_end: range.old_end,
                    }));
                }
            } else if count > 1 {
                steps.push(edit.extent());
            }
            self.text
                .replace_range(edit.start..edit.start + edit.removed.len(), &edit.inserted);
            *caret = if redo { step.after } else { step.before };
            if let Some(previous) = &mut combined {
                previous.append(&edit, &self.text);
            } else {
                combined = Some(edit);
            }
        }
        let edit = combined?;
        self.history.traversals += 1;
        if edit.inserted == edit.removed {
            return None;
        }
        let mut change = self.commit(before, edit);
        change.steps = steps;
        self.history.revision = self.revision;
        Some(change)
    }
}
