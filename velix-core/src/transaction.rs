use ropey::Rope;
use thiserror::Error;

use crate::selection::{Range, Selection};

#[derive(Debug, Error)]
pub enum TransactionError {
    #[error("changeset length mismatch: expected doc len {expected}, got {actual}")]
    LengthMismatch { expected: usize, actual: usize },
}

/// Position mapping association bias across insertions at a given offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assoc {
    /// Stay before text inserted at this position.
    Before,
    /// Move after text inserted at this position.
    After,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Retain(usize),
    Delete(usize),
    Insert(String),
}

/// An operational-transform style ChangeSet over a Rope (char-indexed), modeled after Helix.
/// A ChangeSet completely describes a single atomic transformation of a document of length `len`
/// into a document of length `len_after`, supporting simultaneous multi-cursor edits, lossless
/// inversion, composition, and cursor/mark position mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSet {
    ops: Vec<Operation>,
    /// Char length of the document before applying this ChangeSet.
    len: usize,
    /// Char length of the document after applying this ChangeSet.
    len_after: usize,
}

/// Single diff chunk yielded for Tree-sitter incremental edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSpan {
    pub from_char: usize,
    pub to_char: usize,
    pub inserted: String,
}

impl ChangeSet {
    pub fn new(len: usize) -> Self {
        let mut ops = Vec::new();
        if len > 0 {
            ops.push(Operation::Retain(len));
        }
        Self {
            ops,
            len,
            len_after: len,
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            ops: Vec::with_capacity(capacity),
            len: 0,
            len_after: 0,
        }
    }

    pub fn ops(&self) -> &[Operation] {
        &self.ops
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn len_after(&self) -> usize {
        self.len_after
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
            || (self.ops.len() == 1 && matches!(self.ops[0], Operation::Retain(_)))
    }

    pub fn retain(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        self.len += n;
        self.len_after += n;
        if let Some(Operation::Retain(prev)) = self.ops.last_mut() {
            *prev += n;
        } else {
            self.ops.push(Operation::Retain(n));
        }
    }

    pub fn delete(&mut self, n: usize) {
        if n == 0 {
            return;
        }
        self.len += n;
        // Canonical ordering: Delete before Insert so replacements are normalized.
        match self.ops.last_mut() {
            Some(Operation::Delete(prev)) => {
                *prev += n;
            }
            Some(Operation::Insert(_)) => {
                let ins = self.ops.pop().unwrap();
                if let Some(Operation::Delete(prev)) = self.ops.last_mut() {
                    *prev += n;
                } else {
                    self.ops.push(Operation::Delete(n));
                }
                self.ops.push(ins);
            }
            _ => {
                self.ops.push(Operation::Delete(n));
            }
        }
    }

    pub fn insert(&mut self, text: impl Into<String>) {
        let text = text.into();
        let char_len = text.chars().count();
        if char_len == 0 {
            return;
        }
        self.len_after += char_len;
        if let Some(Operation::Insert(prev)) = self.ops.last_mut() {
            prev.push_str(&text);
        } else {
            self.ops.push(Operation::Insert(text));
        }
    }

    /// Apply this ChangeSet directly to a `Rope`.
    pub fn apply(&self, text: &mut Rope) -> Result<(), TransactionError> {
        if text.len_chars() != self.len {
            return Err(TransactionError::LengthMismatch {
                expected: self.len,
                actual: text.len_chars(),
            });
        }
        let mut pos = 0usize;
        for op in &self.ops {
            match op {
                Operation::Retain(n) => {
                    pos += *n;
                }
                Operation::Delete(n) => {
                    text.remove(pos..pos + *n);
                }
                Operation::Insert(s) => {
                    text.insert(pos, s);
                    pos += s.chars().count();
                }
            }
        }
        Ok(())
    }

    /// Produce the exact inverse ChangeSet given the original document BEFORE `self` was applied.
    pub fn invert(&self, original: &Rope) -> ChangeSet {
        let mut inv = ChangeSet::with_capacity(self.ops.len());
        let mut pos = 0usize;
        for op in &self.ops {
            match op {
                Operation::Retain(n) => {
                    inv.retain(*n);
                    pos += *n;
                }
                Operation::Delete(n) => {
                    let deleted = original.slice(pos..pos + *n).to_string();
                    inv.insert(deleted);
                    pos += *n;
                }
                Operation::Insert(s) => {
                    inv.delete(s.chars().count());
                }
            }
        }
        inv
    }

    /// Map a char index from the old document into the new document.
    pub fn map_pos(&self, target: usize, assoc: Assoc) -> usize {
        let mut old_pos = 0usize;
        let mut new_pos = 0usize;

        for op in &self.ops {
            match op {
                Operation::Retain(n) => {
                    if target < old_pos + *n {
                        return new_pos + (target - old_pos);
                    }
                    if target == old_pos + *n && assoc == Assoc::Before {
                        return new_pos + *n;
                    }
                    old_pos += *n;
                    new_pos += *n;
                }
                Operation::Delete(n) => {
                    if target <= old_pos + *n {
                        // Inside or right at end of deleted region: clamp to deletion point
                        if target < old_pos + *n || assoc == Assoc::Before {
                            return new_pos;
                        }
                    }
                    old_pos += *n;
                }
                Operation::Insert(s) => {
                    let ins_len = s.chars().count();
                    if target == old_pos && assoc == Assoc::Before {
                        return new_pos;
                    }
                    new_pos += ins_len;
                }
            }
        }
        new_pos
    }

    /// Return concrete `(from_char, to_char, inserted)` edits in pre-edit coordinates,
    /// ordered sequentially, suitable for updating Tree-sitter incrementally.
    pub fn change_spans(&self) -> Vec<ChangeSpan> {
        let mut spans = Vec::new();
        let mut old_pos = 0usize;
        let mut i = 0;
        while i < self.ops.len() {
            match &self.ops[i] {
                Operation::Retain(n) => {
                    old_pos += *n;
                    i += 1;
                }
                Operation::Delete(n) => {
                    let from_char = old_pos;
                    let to_char = old_pos + *n;
                    old_pos = to_char;
                    let inserted = if let Some(Operation::Insert(s)) = self.ops.get(i + 1) {
                        i += 2;
                        s.clone()
                    } else {
                        i += 1;
                        String::new()
                    };
                    spans.push(ChangeSpan {
                        from_char,
                        to_char,
                        inserted,
                    });
                }
                Operation::Insert(s) => {
                    spans.push(ChangeSpan {
                        from_char: old_pos,
                        to_char: old_pos,
                        inserted: s.clone(),
                    });
                    i += 1;
                }
            }
        }
        spans
    }
}

/// An atomic document transaction pairing a `ChangeSet` with an optional post-edit `Selection`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub changes: ChangeSet,
    pub selection: Option<Selection>,
}

impl Transaction {
    pub fn new(changes: ChangeSet) -> Self {
        Self {
            changes,
            selection: None,
        }
    }

    pub fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = Some(selection);
        self
    }

    pub fn changes(&self) -> &ChangeSet {
        &self.changes
    }

    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }

    /// Build a Transaction from sorted, non-overlapping `(from, to, replacement)` edits.
    pub fn change(
        doc: &Rope,
        changes: impl IntoIterator<Item = (usize, usize, Option<String>)>,
    ) -> Self {
        let doc_len = doc.len_chars();
        let mut cs = ChangeSet::with_capacity(8);
        let mut last = 0usize;

        let mut sorted: Vec<(usize, usize, Option<String>)> = changes.into_iter().collect();
        sorted.sort_by_key(|(from, to, _)| (*from, *to));

        for (from, to, replacement) in sorted {
            let from = from.min(doc_len);
            let to = to.min(doc_len).max(from);
            if from < last {
                // Skip or clamp overlapping edit
                let clamped_from = last;
                if clamped_from < to {
                    cs.delete(to - clamped_from);
                    last = to;
                }
                if let Some(s) = replacement {
                    cs.insert(s);
                }
                continue;
            }
            if from > last {
                cs.retain(from - last);
            }
            if to > from {
                cs.delete(to - from);
            }
            if let Some(s) = replacement {
                cs.insert(s);
            }
            last = to;
        }

        if last < doc_len {
            cs.retain(doc_len - last);
        }

        Self::new(cs)
    }

    /// Helix-style multi-cursor builder: apply `f` to every range in `selection` to produce
    /// simultaneous edits in a single atomic transaction.
    pub fn change_by_selection<F>(doc: &Rope, selection: &Selection, mut f: F) -> Self
    where
        F: FnMut(Range) -> (usize, usize, Option<String>),
    {
        let edits: Vec<_> = selection.iter().map(|&r| f(r)).collect();
        Self::change(doc, edits)
    }

    /// Insert `text` at every cursor position in `selection`, moving cursors past inserted text.
    pub fn insert(doc: &Rope, selection: &Selection, text: &str) -> Self {
        let tx = Self::change_by_selection(doc, selection, |r| {
            (r.head, r.head, Some(text.to_string()))
        });
        let mapped = selection.map(&tx.changes);
        tx.with_selection(mapped)
    }

    /// Delete the given `(from, to)` ranges simultaneously.
    pub fn delete(doc: &Rope, ranges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        Self::change(doc, ranges.into_iter().map(|(f, t)| (f, t, None)))
    }

    pub fn apply(&self, text: &mut Rope) -> Result<(), TransactionError> {
        self.changes.apply(text)
    }

    pub fn invert(&self, original: &Rope, prev_selection: &Selection) -> Self {
        Self {
            changes: self.changes.invert(original),
            selection: Some(prev_selection.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smallvec::smallvec;

    #[test]
    fn multi_cursor_insert_and_invert() {
        let mut rope = Rope::from_str("foo\nbar\nbaz\n");
        let original = rope.clone();
        let sel = Selection::new(
            smallvec![Range::point(0), Range::point(4), Range::point(8)],
            0,
        );

        let tx = Transaction::insert(&rope, &sel, "> ");
        tx.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "> foo\n> bar\n> baz\n");

        let new_sel = tx.selection().unwrap();
        assert_eq!(new_sel.ranges()[0], Range::point(2));
        assert_eq!(new_sel.ranges()[1], Range::point(8));
        assert_eq!(new_sel.ranges()[2], Range::point(14));

        let inv = tx.invert(&original, &sel);
        inv.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "foo\nbar\nbaz\n");
    }

    #[test]
    fn change_by_selection_replaces_words() {
        let mut rope = Rope::from_str("hello world hello");
        let sel = Selection::new(smallvec![Range::new(0, 5), Range::new(12, 17)], 0);
        let tx = Transaction::change_by_selection(&rope, &sel, |r| {
            (r.from(), r.to(), Some("velix".to_string()))
        });
        tx.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "velix world velix");
    }
}
