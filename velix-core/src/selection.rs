use ropey::RopeSlice;
use serde::{Deserialize, Serialize};
use smallvec::{smallvec, SmallVec};

use crate::transaction::{Assoc, ChangeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Forward,
    Backward,
}

/// A single cursor/selection range in char indices, modeled after Helix's `Range`.
/// `anchor` is where the selection started; `head` is the active cursor end.
/// When `anchor == head`, the range represents a point cursor (rendered as a block
/// cursor on the char at `head` in Normal mode, or a bar before `head` in Insert mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub anchor: usize,
    pub head: usize,
}

impl Range {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn point(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    #[inline]
    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }

    #[inline]
    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.to() - self.from()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    #[inline]
    pub fn direction(&self) -> Direction {
        if self.head >= self.anchor {
            Direction::Forward
        } else {
            Direction::Backward
        }
    }

    /// Returns the character index of the cursor itself.
    /// In non-empty forward selections, the visual block cursor rests on `head - 1`.
    #[inline]
    pub fn cursor(&self, slice: RopeSlice) -> usize {
        let len = slice.len_chars();
        if self.head > self.anchor {
            self.head.saturating_sub(1).min(len)
        } else {
            self.head.min(len)
        }
    }

    /// Move the cursor to `pos`, optionally extending the selection from `anchor`.
    pub fn put_cursor(&self, slice: RopeSlice, pos: usize, extend: bool) -> Self {
        let pos = pos.min(slice.len_chars());
        if extend {
            Self {
                anchor: self.anchor.min(slice.len_chars()),
                head: pos,
            }
        } else {
            Self::point(pos)
        }
    }

    pub fn flip(&self) -> Self {
        Self {
            anchor: self.head,
            head: self.anchor,
        }
    }

    pub fn fragment<'a>(&self, slice: RopeSlice<'a>) -> RopeSlice<'a> {
        let len = slice.len_chars();
        let start = self.from().min(len);
        let end = self.to().min(len);
        slice.slice(start..end)
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        if self.is_empty() && other.is_empty() {
            self.from() == other.from()
        } else if self.is_empty() {
            self.from() >= other.from() && self.from() < other.to()
        } else if other.is_empty() {
            other.from() >= self.from() && other.from() < self.to()
        } else {
            self.from() < other.to() && other.from() < self.to()
        }
    }

    pub fn merge(&self, other: &Self) -> Self {
        let start = self.from().min(other.from());
        let end = self.to().max(other.to());
        match self.direction() {
            Direction::Forward => Self::new(start, end),
            Direction::Backward => Self::new(end, start),
        }
    }

    pub fn clamp(&self, max_len: usize) -> Self {
        Self {
            anchor: self.anchor.min(max_len),
            head: self.head.min(max_len),
        }
    }

    /// Map this range across a `ChangeSet`.
    pub fn map(&self, changes: &ChangeSet) -> Self {
        if self.is_empty() {
            let pos = changes.map_pos(self.head, Assoc::After);
            Self::point(pos)
        } else {
            let (from_assoc, to_assoc) = (Assoc::After, Assoc::Before);
            let new_from = changes.map_pos(self.from(), from_assoc);
            let new_to = changes.map_pos(self.to(), to_assoc).max(new_from);
            match self.direction() {
                Direction::Forward => Self::new(new_from, new_to),
                Direction::Backward => Self::new(new_to, new_from),
            }
        }
    }
}

/// Multi-cursor selection invariant (Helix style):
/// - Always contains at least 1 `Range`
/// - Ranges are sorted ascending by `(from, to)`
/// - No two ranges overlap (normalized via merge)
/// - `primary_index` is always `< ranges.len()`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    ranges: SmallVec<[Range; 1]>,
    primary_index: usize,
}

impl Default for Selection {
    fn default() -> Self {
        Self::point(0)
    }
}

impl Selection {
    pub fn point(pos: usize) -> Self {
        Self {
            ranges: smallvec![Range::point(pos)],
            primary_index: 0,
        }
    }

    pub fn single(anchor: usize, head: usize) -> Self {
        Self {
            ranges: smallvec![Range::new(anchor, head)],
            primary_index: 0,
        }
    }

    pub fn new(ranges: SmallVec<[Range; 1]>, primary_index: usize) -> Self {
        if ranges.is_empty() {
            return Self::point(0);
        }
        let primary_index = primary_index.min(ranges.len() - 1);
        let mut sel = Self {
            ranges,
            primary_index,
        };
        sel.normalize();
        sel
    }

    #[inline]
    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    #[inline]
    pub fn primary_index(&self) -> usize {
        self.primary_index
    }

    #[inline]
    pub fn primary(&self) -> Range {
        self.ranges[self.primary_index]
    }

    pub fn primary_mut(&mut self) -> &mut Range {
        &mut self.ranges[self.primary_index]
    }

    pub fn iter(&self) -> impl Iterator<Item = &Range> {
        self.ranges.iter()
    }

    /// Sort ranges and merge overlapping ones while preserving `primary_index`.
    fn normalize(&mut self) {
        if self.ranges.len() <= 1 {
            self.primary_index = 0;
            return;
        }

        let primary_range = self.ranges[self.primary_index];

        // Track original index so we know which range was primary even with duplicates.
        let mut indexed: SmallVec<[(Range, bool); 4]> = self
            .ranges
            .iter()
            .enumerate()
            .map(|(i, &r)| (r, i == self.primary_index))
            .collect();

        indexed.sort_by_key(|(r, _)| (r.from(), r.to()));

        let mut merged: SmallVec<[Range; 1]> = SmallVec::with_capacity(indexed.len());
        let mut new_primary = 0usize;

        for (r, is_primary) in indexed {
            if let Some(last) = merged.last_mut() {
                if last.overlaps(&r) {
                    *last = last.merge(&r);
                    if is_primary {
                        new_primary = merged.len() - 1;
                    }
                    continue;
                }
            }
            if is_primary {
                new_primary = merged.len();
            }
            merged.push(r);
        }

        // Fallback if somehow missed
        if new_primary >= merged.len() {
            new_primary = merged
                .iter()
                .position(|r| r.overlaps(&primary_range))
                .unwrap_or(0);
        }

        self.ranges = merged;
        self.primary_index = new_primary;
    }

    /// Add a new cursor/range and make it primary.
    pub fn push(mut self, range: Range) -> Self {
        self.ranges.push(range);
        self.primary_index = self.ranges.len() - 1;
        self.normalize();
        self
    }

    /// Remove the cursor at `idx` (no-op if only one cursor remains).
    pub fn remove(mut self, idx: usize) -> Self {
        if self.ranges.len() <= 1 || idx >= self.ranges.len() {
            return self;
        }
        self.ranges.remove(idx);
        if self.primary_index >= self.ranges.len() {
            self.primary_index = self.ranges.len() - 1;
        } else if idx < self.primary_index {
            self.primary_index -= 1;
        }
        self
    }

    /// Collapse all cursors down to just the primary cursor.
    pub fn into_single(self) -> Self {
        Self::new(smallvec![self.primary()], 0)
    }

    /// Rotate which cursor is primary (`+1` next, `-1` prev).
    pub fn rotate(mut self, offset: isize) -> Self {
        let len = self.ranges.len() as isize;
        if len > 1 {
            self.primary_index = ((self.primary_index as isize + offset).rem_euclid(len)) as usize;
        }
        self
    }

    /// Transform every range in the selection and normalize.
    pub fn transform<F>(mut self, mut f: F) -> Self
    where
        F: FnMut(Range) -> Range,
    {
        for r in &mut self.ranges {
            *r = f(*r);
        }
        self.normalize();
        self
    }

    /// Transform every range into zero or more ranges (used by regex split/select).
    pub fn transform_iter<F, I>(self, mut f: F) -> Self
    where
        F: FnMut(Range) -> I,
        I: IntoIterator<Item = Range>,
    {
        let mut out: SmallVec<[Range; 1]> = SmallVec::new();
        for r in self.ranges {
            out.extend(f(r));
        }
        if out.is_empty() {
            Self::point(0)
        } else {
            Self::new(out, 0)
        }
    }

    pub fn clamp(self, max_len: usize) -> Self {
        self.transform(|r| r.clamp(max_len))
    }

    pub fn map(&self, changes: &ChangeSet) -> Self {
        let mapped: SmallVec<[Range; 1]> = self.ranges.iter().map(|r| r.map(changes)).collect();
        Self::new(mapped, self.primary_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_normalizes_and_merges_overlaps() {
        let sel = Selection::new(
            smallvec![Range::new(10, 15), Range::new(2, 6), Range::new(4, 8)],
            0,
        );
        assert_eq!(sel.len(), 2);
        assert_eq!(sel.ranges()[0], Range::new(2, 8));
        assert_eq!(sel.ranges()[1], Range::new(10, 15));
        assert_eq!(sel.primary(), Range::new(10, 15));
    }

    #[test]
    fn selection_push_and_rotate() {
        let sel = Selection::point(5).push(Range::point(1)).push(Range::point(9));
        assert_eq!(sel.len(), 3);
        assert_eq!(sel.primary(), Range::point(9));
        let sel = sel.rotate(1);
        assert_eq!(sel.primary(), Range::point(1));
        let sel = sel.into_single();
        assert_eq!(sel.len(), 1);
        assert_eq!(sel.primary(), Range::point(1));
    }
}
