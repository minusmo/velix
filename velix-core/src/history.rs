use std::num::NonZeroUsize;
use std::time::Instant;

use ropey::Rope;

use crate::selection::Selection;
use crate::transaction::{ChangeSet, Transaction};

#[derive(Debug, Clone)]
pub struct Revision {
    pub parent: usize,
    pub last_child: Option<NonZeroUsize>,
    pub transaction: Transaction,
    pub inversion: Transaction,
    pub group_id: Option<u64>,
    pub timestamp: Instant,
}

/// Revision-tree undo/redo history modeled after Helix's `History` (and Vim's undo tree).
/// Supports optional transaction grouping so an entire Vim `ci"hello<Esc>` session
/// undoes and redoes as a single atomic step.
#[derive(Debug, Clone)]
pub struct History {
    revisions: Vec<Revision>,
    current: usize,
    next_group_id: u64,
    active_group: Option<u64>,
    /// An enclosing group (a macro) that stays open while inner groups come and go.
    block: Option<u64>,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    pub fn new() -> Self {
        let empty = Transaction::new(ChangeSet::new(0));
        Self {
            revisions: vec![Revision {
                parent: 0,
                last_child: None,
                transaction: empty.clone(),
                inversion: empty,
                group_id: None,
                timestamp: Instant::now(),
            }],
            current: 0,
            next_group_id: 1,
            active_group: None,
            block: None,
        }
    }

    pub fn current_revision(&self) -> usize {
        self.current
    }

    pub fn at_root(&self) -> bool {
        self.current == 0
    }

    pub fn revision_count(&self) -> usize {
        self.revisions.len()
    }

    pub fn begin_group(&mut self) {
        if self.active_group.is_none() {
            self.active_group = Some(self.new_group_id());
        }
    }

    fn new_group_id(&mut self) -> u64 {
        let id = self.next_group_id;
        self.next_group_id += 1;
        id
    }

    /// Make everything until `end_block` a single undo step, including whole groups.
    pub fn begin_block(&mut self) {
        if self.block.is_none() {
            self.block = Some(self.new_group_id());
        }
    }

    pub fn end_block(&mut self) {
        self.block = None;
    }

    pub fn end_group(&mut self) {
        self.active_group = None;
    }

    /// Record a transaction applied to `original_doc` when selection was `prev_selection`.
    pub fn commit_revision(
        &mut self,
        transaction: Transaction,
        original_doc: &Rope,
        prev_selection: &Selection,
    ) {
        if transaction.changes.is_empty() {
            return;
        }
        let inversion = transaction.invert(original_doc, prev_selection);
        let new_id = self.revisions.len();
        let parent = self.current;
        self.revisions[parent].last_child = NonZeroUsize::new(new_id);
        self.revisions.push(Revision {
            parent,
            last_child: None,
            transaction,
            inversion,
            group_id: self.block.or(self.active_group),
            timestamp: Instant::now(),
        });
        self.current = new_id;
    }

    /// Step backward one revision (or one entire undo group) and return the inversion transactions in order.
    pub fn undo_group(&mut self) -> Vec<Transaction> {
        if self.current == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let target_group = self.revisions[self.current].group_id;
        loop {
            if self.current == 0 {
                break;
            }
            if target_group.is_some() && self.revisions[self.current].group_id != target_group {
                break;
            }
            let rev_id = self.current;
            let parent = self.revisions[rev_id].parent;
            self.revisions[parent].last_child = NonZeroUsize::new(rev_id);
            self.current = parent;
            out.push(self.revisions[rev_id].inversion.clone());
            if target_group.is_none() {
                break;
            }
        }
        out
    }

    /// Step forward one revision (or one entire undo group) and return the forward transactions in order.
    pub fn redo_group(&mut self) -> Vec<Transaction> {
        let Some(first_child) = self.revisions[self.current].last_child else {
            return Vec::new();
        };
        let target_group = self.revisions[first_child.get()].group_id;
        let mut out = Vec::new();
        while let Some(child) = self.revisions[self.current].last_child {
            let cid = child.get();
            if target_group.is_some() && self.revisions[cid].group_id != target_group {
                break;
            }
            self.current = cid;
            out.push(self.revisions[cid].transaction.clone());
            if target_group.is_none() {
                break;
            }
        }
        out
    }

    pub fn undo(&mut self) -> Option<&Transaction> {
        if self.current == 0 {
            return None;
        }
        let rev_id = self.current;
        let parent = self.revisions[rev_id].parent;
        self.revisions[parent].last_child = NonZeroUsize::new(rev_id);
        self.current = parent;
        Some(&self.revisions[rev_id].inversion)
    }

    pub fn redo(&mut self) -> Option<&Transaction> {
        let child = self.revisions[self.current].last_child?.get();
        self.current = child;
        Some(&self.revisions[child].transaction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_tree() {
        let mut rope = Rope::from_str("abc");
        let sel = Selection::point(3);
        let mut hist = History::new();

        let tx1 = Transaction::insert(&rope, &sel, "def");
        hist.commit_revision(tx1.clone(), &rope, &sel);
        tx1.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "abcdef");

        let sel2 = tx1.selection().unwrap().clone();
        let tx2 = Transaction::insert(&rope, &sel2, "ghi");
        hist.commit_revision(tx2.clone(), &rope, &sel2);
        tx2.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "abcdefghi");

        let u1 = hist.undo().unwrap().clone();
        u1.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "abcdef");

        let u2 = hist.undo().unwrap().clone();
        u2.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "abc");
        assert!(hist.undo().is_none());

        let r1 = hist.redo().unwrap().clone();
        r1.apply(&mut rope).unwrap();
        assert_eq!(rope.to_string(), "abcdef");
    }

    #[test]
    fn grouped_undo_undoes_entire_session() {
        let mut rope = Rope::from_str("");
        let mut sel = Selection::point(0);
        let mut hist = History::new();

        hist.begin_group();
        for ch in ["h", "i", "!"] {
            let tx = Transaction::insert(&rope, &sel, ch);
            hist.commit_revision(tx.clone(), &rope, &sel);
            tx.apply(&mut rope).unwrap();
            sel = tx.selection().unwrap().clone();
        }
        hist.end_group();
        assert_eq!(rope.to_string(), "hi!");

        for tx in hist.undo_group() {
            tx.apply(&mut rope).unwrap();
        }
        assert_eq!(rope.to_string(), "");

        for tx in hist.redo_group() {
            tx.apply(&mut rope).unwrap();
        }
        assert_eq!(rope.to_string(), "hi!");
    }
}
