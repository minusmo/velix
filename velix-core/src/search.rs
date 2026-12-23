use regex::Regex;
use ropey::RopeSlice;
use smallvec::SmallVec;

use crate::selection::{Direction, Range, Selection};
use crate::textobject::{word_object, TextObjectType};

/// Find the next (or previous) regex match from `start_char`, wrapping around the document.
pub fn find_regex_match(
    slice: RopeSlice,
    pattern: &str,
    start_char: usize,
    dir: Direction,
) -> Result<Option<(usize, usize)>, regex::Error> {
    if pattern.is_empty() || slice.len_chars() == 0 {
        return Ok(None);
    }
    let re = Regex::new(pattern)?;
    let full = slice.to_string();
    let len = slice.len_chars();
    let start_char = start_char.min(len);
    let start_byte = slice.char_to_byte(start_char);

    match dir {
        Direction::Forward => {
            // Search after start_byte first, then wrap from beginning.
            let search_from = if start_char < len {
                slice.char_to_byte((start_char + 1).min(len))
            } else {
                full.len()
            };
            if let Some(m) = re.find(&full[search_from..]) {
                let s = slice.byte_to_char(search_from + m.start());
                let e = slice.byte_to_char(search_from + m.end());
                return Ok(Some((s, e)));
            }
            if let Some(m) = re.find(&full) {
                let s = slice.byte_to_char(m.start());
                let e = slice.byte_to_char(m.end());
                return Ok(Some((s, e)));
            }
            Ok(None)
        }
        Direction::Backward => {
            let mut last_before = None;
            let mut last_overall = None;
            for m in re.find_iter(&full) {
                let s = slice.byte_to_char(m.start());
                let e = slice.byte_to_char(m.end());
                if m.start() < start_byte {
                    last_before = Some((s, e));
                }
                last_overall = Some((s, e));
            }
            Ok(last_before.or(last_overall))
        }
    }
}

/// Find all regex matches in the document (for search highlight rendering).
pub fn find_all_matches(slice: RopeSlice, pattern: &str) -> Vec<(usize, usize)> {
    if pattern.is_empty() || slice.len_chars() == 0 {
        return Vec::new();
    }
    let Ok(re) = Regex::new(pattern) else {
        return Vec::new();
    };
    let full = slice.to_string();
    re.find_iter(&full)
        .map(|m| (slice.byte_to_char(m.start()), slice.byte_to_char(m.end())))
        .collect()
}

/// Helix's signature `s` command: select all regex matches inside the current selections,
/// turning them into native multi-cursors!
pub fn select_regex_in_selection(
    slice: RopeSlice,
    selection: &Selection,
    pattern: &str,
) -> Result<Option<Selection>, regex::Error> {
    if pattern.is_empty() {
        return Ok(None);
    }
    let re = Regex::new(pattern)?;
    let mut matches: SmallVec<[Range; 1]> = SmallVec::new();

    for r in selection.iter() {
        let from = r.from().min(slice.len_chars());
        let to = r.to().min(slice.len_chars());
        let sub = slice.slice(from..to).to_string();
        let base_byte = slice.char_to_byte(from);
        for m in re.find_iter(&sub) {
            let ms = slice.byte_to_char(base_byte + m.start());
            let me = slice.byte_to_char(base_byte + m.end());
            matches.push(Range::new(ms, me));
        }
    }

    if matches.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Selection::new(matches, 0)))
    }
}

/// Helix's signature `S` command: split each selection on regex delimiter into multi-cursors!
pub fn split_selection_on_regex(
    slice: RopeSlice,
    selection: &Selection,
    pattern: &str,
) -> Result<Option<Selection>, regex::Error> {
    if pattern.is_empty() {
        return Ok(None);
    }
    let re = Regex::new(pattern)?;
    let mut parts: SmallVec<[Range; 1]> = SmallVec::new();

    for r in selection.iter() {
        let from = r.from().min(slice.len_chars());
        let to = r.to().min(slice.len_chars());
        let sub = slice.slice(from..to).to_string();
        let base_byte = slice.char_to_byte(from);

        let mut last_byte = 0usize;
        for m in re.find_iter(&sub) {
            let ps = slice.byte_to_char(base_byte + last_byte);
            let pe = slice.byte_to_char(base_byte + m.start());
            parts.push(Range::new(ps, pe));
            last_byte = m.end();
        }
        let ps = slice.byte_to_char(base_byte + last_byte);
        parts.push(Range::new(ps, to));
    }

    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Selection::new(parts, 0)))
    }
}

/// Multi-cursor `<C-n>`: if primary is a point cursor, select the word under cursor;
/// otherwise add the next occurrence of the primary selection's text as a new cursor!
pub fn add_next_occurrence(slice: RopeSlice, selection: &Selection) -> Selection {
    let primary = selection.primary();
    if primary.is_empty() {
        if let Some((a, b)) = word_object(slice, primary.head, TextObjectType::Inside, false) {
            let mut ranges: SmallVec<[Range; 1]> = selection.ranges().iter().copied().collect();
            ranges[selection.primary_index()] = Range::new(a, b);
            return Selection::new(ranges, selection.primary_index());
        }
        return selection.clone();
    }

    let needle = primary.fragment(slice).to_string();
    if needle.is_empty() {
        return selection.clone();
    }

    let escaped = regex::escape(&needle);
    let Ok(re) = Regex::new(&escaped) else {
        return selection.clone();
    };

    let full = slice.to_string();
    let search_from_char = primary.to().min(slice.len_chars());
    let search_from_byte = slice.char_to_byte(search_from_char);

    let already_selected = |s: usize, e: usize| -> bool {
        selection
            .iter()
            .any(|r| r.from() == s && r.to() == e)
    };

    // First look after primary
    for m in re.find_iter(&full[search_from_byte..]) {
        let s = slice.byte_to_char(search_from_byte + m.start());
        let e = slice.byte_to_char(search_from_byte + m.end());
        if !already_selected(s, e) {
            return selection.clone().push(Range::new(s, e));
        }
    }

    // Wrap around from start
    for m in re.find_iter(&full[..search_from_byte]) {
        let s = slice.byte_to_char(m.start());
        let e = slice.byte_to_char(m.end());
        if !already_selected(s, e) {
            return selection.clone().push(Range::new(s, e));
        }
    }

    selection.clone()
}
