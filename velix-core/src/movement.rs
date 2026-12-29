use ropey::RopeSlice;

use crate::selection::{Direction, Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharCategory {
    Whitespace,
    Eol,
    Word,
    Punctuation,
}

/// Matches all line-break characters recognized by `ropey`'s default `unicode_lines` mode.
#[inline]
pub fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

#[inline]
pub fn categorize_char(c: char) -> CharCategory {
    if is_line_break(c) {
        CharCategory::Eol
    } else if c.is_whitespace() {
        CharCategory::Whitespace
    } else if c.is_alphanumeric() || c == '_' {
        CharCategory::Word
    } else {
        CharCategory::Punctuation
    }
}

/// Returns the char length of a line excluding its trailing line break (`\n`, `\r\n`, `\r`, or Unicode line breaks).
pub fn line_len_no_newline(slice: RopeSlice, line_idx: usize) -> usize {
    if line_idx >= slice.len_lines() {
        return 0;
    }
    let line = slice.line(line_idx);
    let mut len = line.len_chars();
    if len == 0 {
        return 0;
    }
    let last = line.char(len - 1);
    if last == '\n' {
        len -= 1;
        if len > 0 && line.char(len - 1) == '\r' {
            len -= 1;
        }
    } else if is_line_break(last) {
        len -= 1;
    }
    len
}

/// Returns the char index of the last non-newline char on `line_idx` (or line start if empty).
pub fn line_last_char_idx(slice: RopeSlice, line_idx: usize) -> usize {
    let start = slice.line_to_char(line_idx);
    let len = line_len_no_newline(slice, line_idx);
    if len == 0 {
        start
    } else {
        start + len - 1
    }
}

/// Returns the char index immediately after the last non-newline char on `line_idx` (exclusive end).
pub fn line_end_exclusive(slice: RopeSlice, line_idx: usize) -> usize {
    let start = slice.line_to_char(line_idx);
    start + line_len_no_newline(slice, line_idx)
}

/// Clamp a cursor index so that in Normal mode it stays on a valid non-newline char of its line.
pub fn clamp_normal_pos(slice: RopeSlice, pos: usize) -> usize {
    let len = slice.len_chars();
    if len == 0 {
        return 0;
    }
    let pos = pos.min(len);
    // If pos is at EOF and preceded by '\n', stay on the empty final line only if we have lines,
    // otherwise clamp to last char of line.
    let line_idx = slice.char_to_line(pos.min(len.saturating_sub(1)));
    let line_start = slice.line_to_char(line_idx);
    let line_len = line_len_no_newline(slice, line_idx);
    if pos == len && len > 0 && is_line_break(slice.char(len - 1)) {
        // Empty trailing line after final newline: clamp to previous line's last char if Vim-style
        return pos.min(len);
    }
    if line_len == 0 {
        line_start
    } else {
        pos.min(line_start + line_len - 1)
    }
}

/// Move horizontally within the current line (Vim `h`/`l`).
pub fn move_horizontally(
    slice: RopeSlice,
    pos: usize,
    dir: Direction,
    count: usize,
    allow_eol: bool,
) -> usize {
    if slice.len_chars() == 0 {
        return 0;
    }
    let clamped = pos.min(slice.len_chars());
    let line_idx = slice.char_to_line(clamped.min(slice.len_chars().saturating_sub(1)));
    let line_start = slice.line_to_char(line_idx);
    let line_len = line_len_no_newline(slice, line_idx);
    let max_col = if allow_eol {
        line_len
    } else {
        line_len.saturating_sub(1)
    };
    let cur_col = clamped.saturating_sub(line_start).min(max_col);
    let new_col = match dir {
        Direction::Forward => (cur_col + count).min(max_col),
        Direction::Backward => cur_col.saturating_sub(count),
    };
    line_start + new_col
}

/// Move vertically by `count` lines (Vim `j`/`k`), preserving `goal_col` if given.
pub fn move_vertically(
    slice: RopeSlice,
    pos: usize,
    dir: Direction,
    count: usize,
    goal_col: Option<usize>,
    allow_eol: bool,
) -> (usize, usize) {
    let total_lines = effective_line_count(slice);
    if total_lines == 0 {
        return (0, 0);
    }
    let clamped = pos.min(slice.len_chars());
    let cur_line = slice
        .char_to_line(clamped.min(slice.len_chars().saturating_sub(1)))
        .min(total_lines - 1);
    let line_start = slice.line_to_char(cur_line);
    let col = goal_col.unwrap_or_else(|| clamped.saturating_sub(line_start));

    let target_line = match dir {
        Direction::Forward => (cur_line + count).min(total_lines - 1),
        Direction::Backward => cur_line.saturating_sub(count),
    };

    let target_start = slice.line_to_char(target_line);
    let target_len = line_len_no_newline(slice, target_line);
    let max_col = if allow_eol {
        target_len
    } else {
        target_len.saturating_sub(1)
    };
    (target_start + col.min(max_col), col)
}

/// Number of editable lines in a Rope (ignores the phantom empty line after a trailing line break).
pub fn effective_line_count(slice: RopeSlice) -> usize {
    let len = slice.len_chars();
    if len == 0 {
        return 1;
    }
    let lines = slice.len_lines();
    if is_line_break(slice.char(len - 1)) && lines > 1 {
        lines - 1
    } else {
        lines
    }
}

/// First character of the line (`0`).
pub fn move_line_start(slice: RopeSlice, pos: usize) -> usize {
    if slice.len_chars() == 0 {
        return 0;
    }
    let line = slice.char_to_line(pos.min(slice.len_chars().saturating_sub(1)));
    slice.line_to_char(line)
}

/// First non-whitespace character of the line (`^`).
pub fn move_first_non_whitespace(slice: RopeSlice, pos: usize) -> usize {
    if slice.len_chars() == 0 {
        return 0;
    }
    let line_idx = slice.char_to_line(pos.min(slice.len_chars().saturating_sub(1)));
    let start = slice.line_to_char(line_idx);
    let len = line_len_no_newline(slice, line_idx);
    for col in 0..len {
        let c = slice.char(start + col);
        if !c.is_whitespace() {
            return start + col;
        }
    }
    start + len.saturating_sub(1)
}

fn is_blank(c: char) -> bool {
    matches!(categorize_char(c), CharCategory::Whitespace | CharCategory::Eol)
}

/// Whether `pos` is on a line without any characters. Word motions stop there like in Vim.
fn is_empty_line_at(slice: RopeSlice, pos: usize) -> bool {
    is_line_break(slice.char(pos)) && slice.line_to_char(slice.char_to_line(pos)) == pos
}

/// Vim `w` / `W`: move to start of next word / WORD.
pub fn move_next_word_start(slice: RopeSlice, mut pos: usize, long: bool, count: usize) -> usize {
    let len = slice.len_chars();
    if len == 0 {
        return 0;
    }
    // The line break at the end of the text is no place for the cursor.
    let last = line_last_char_idx(slice, effective_line_count(slice) - 1);
    for _ in 0..count {
        if pos >= last {
            return last;
        }
        let start_cat = categorize_char(slice.char(pos));
        if start_cat != CharCategory::Whitespace && start_cat != CharCategory::Eol {
            // Skip current word
            while pos < len {
                let cat = categorize_char(slice.char(pos));
                let same = if long {
                    cat != CharCategory::Whitespace && cat != CharCategory::Eol
                } else {
                    cat == start_cat
                };
                if !same {
                    break;
                }
                pos += 1;
            }
        }
        // Skip whitespace/newlines, but stop at an empty line
        if start_cat == CharCategory::Eol {
            pos += 1;
        }
        while pos < len && is_blank(slice.char(pos)) && !is_empty_line_at(slice, pos) {
            pos += 1;
        }
    }
    pos.min(last)
}

/// Variant of `w` used by Vim operators like `dw`/`cw` (does not cross newline into next line's indent unnecessarily,
/// and stops at end of line if remaining chars are on same line).
pub fn move_next_word_start_operator(
    slice: RopeSlice,
    mut pos: usize,
    long: bool,
    count: usize,
) -> usize {
    let len = slice.len_chars();
    if len == 0 || pos >= len {
        return len;
    }
    for step in 0..count {
        if pos >= len {
            break;
        }
        let is_last_step = step + 1 == count;
        let start_line = slice.char_to_line(pos);
        let start_cat = categorize_char(slice.char(pos));
        if start_cat == CharCategory::Eol {
            pos += 1;
            if is_last_step {
                break;
            }
        } else if start_cat != CharCategory::Whitespace {
            while pos < len {
                let cat = categorize_char(slice.char(pos));
                let same = if long {
                    cat != CharCategory::Whitespace && cat != CharCategory::Eol
                } else {
                    cat == start_cat
                };
                if !same {
                    break;
                }
                pos += 1;
            }
        }
        while pos < len && is_blank(slice.char(pos)) && !is_empty_line_at(slice, pos) {
            // On last step, stop before the newline so `dw` at end of line doesn't join lines!
            let at_line_end = categorize_char(slice.char(pos)) == CharCategory::Eol;
            if at_line_end && is_last_step && slice.char_to_line(pos) == start_line {
                break;
            }
            pos += 1;
        }
    }
    if pos >= len {
        // Leave the line break at the end of the text alone.
        return line_end_exclusive(slice, effective_line_count(slice) - 1);
    }
    pos
}

/// Vim `b` / `B`: move to start of previous word / WORD.
pub fn move_prev_word_start(slice: RopeSlice, mut pos: usize, long: bool, count: usize) -> usize {
    let len = slice.len_chars();
    if len == 0 || pos == 0 {
        return 0;
    }
    // At the end of the text there is no character under the cursor.
    pos = pos.min(len);
    for _ in 0..count {
        if pos == 0 {
            return 0;
        }
        pos -= 1;
        // Skip whitespace backwards, but stop at an empty line
        while pos > 0 && is_blank(slice.char(pos)) && !is_empty_line_at(slice, pos) {
            pos -= 1;
        }
        let target_cat = categorize_char(slice.char(pos));
        if target_cat == CharCategory::Whitespace || target_cat == CharCategory::Eol {
            continue;
        }
        while pos > 0 {
            let prev_cat = categorize_char(slice.char(pos - 1));
            let same = if long {
                prev_cat != CharCategory::Whitespace && prev_cat != CharCategory::Eol
            } else {
                prev_cat == target_cat
            };
            if same {
                pos -= 1;
            } else {
                break;
            }
        }
    }
    pos
}

/// Last character of the word / WORD at `pos`.
pub fn word_end_at(slice: RopeSlice, mut pos: usize, long: bool) -> usize {
    let len = slice.len_chars();
    let class = |pos: usize| match categorize_char(slice.char(pos)) {
        CharCategory::Punctuation if long => CharCategory::Word,
        cat => cat,
    };
    while pos + 1 < len && class(pos + 1) == class(pos) {
        pos += 1;
    }
    pos
}

/// Vim `e` / `E`: move to end of current/next word / WORD (inclusive char index).
pub fn move_next_word_end(slice: RopeSlice, mut pos: usize, long: bool, count: usize) -> usize {
    let len = slice.len_chars();
    if len == 0 {
        return 0;
    }
    pos = pos.min(len - 1);
    for _ in 0..count {
        if pos + 1 >= len {
            return len - 1;
        }
        pos += 1;
        // Skip whitespace
        while pos < len {
            let cat = categorize_char(slice.char(pos));
            if cat == CharCategory::Whitespace || cat == CharCategory::Eol {
                pos += 1;
            } else {
                break;
            }
        }
        if pos >= len {
            return len - 1;
        }
        let target_cat = categorize_char(slice.char(pos));
        while pos + 1 < len {
            let next_cat = categorize_char(slice.char(pos + 1));
            let same = if long {
                next_cat != CharCategory::Whitespace && next_cat != CharCategory::Eol
            } else {
                next_cat == target_cat
            };
            if same {
                pos += 1;
            } else {
                break;
            }
        }
    }
    pos.min(len - 1)
}

/// Vim `ge` / `gE`: move to end of previous word / WORD.
pub fn move_prev_word_end(slice: RopeSlice, mut pos: usize, long: bool, count: usize) -> usize {
    let len = slice.len_chars();
    if len == 0 || pos == 0 {
        return 0;
    }
    // The end of the text counts as a line break.
    pos = pos.min(len);
    for _ in 0..count {
        if pos == 0 {
            return 0;
        }
        let start_cat = slice.get_char(pos).map_or(CharCategory::Eol, categorize_char);
        if start_cat != CharCategory::Whitespace && start_cat != CharCategory::Eol {
            while pos > 0 {
                let cat = categorize_char(slice.char(pos));
                let same = if long {
                    cat != CharCategory::Whitespace && cat != CharCategory::Eol
                } else {
                    cat == start_cat
                };
                if same {
                    pos -= 1;
                } else {
                    break;
                }
            }
        }
        if start_cat == CharCategory::Eol {
            pos -= 1;
        }
        while pos > 0 && is_blank(slice.char(pos)) && !is_empty_line_at(slice, pos) {
            pos -= 1;
        }
    }
    pos
}

/// Vim `f`/`F`/`t`/`T`: find character on the current line.
pub fn find_char_on_line(
    slice: RopeSlice,
    pos: usize,
    target: char,
    dir: Direction,
    till: bool,
    count: usize,
) -> Option<usize> {
    let len = slice.len_chars();
    if len == 0 {
        return None;
    }
    let clamped = pos.min(len - 1);
    let line_idx = slice.char_to_line(clamped);
    let line_start = slice.line_to_char(line_idx);
    let line_end = line_start + line_len_no_newline(slice, line_idx);

    let mut remaining = count.max(1);
    match dir {
        Direction::Forward => {
            let mut idx = clamped + 1;
            while idx < line_end {
                if slice.char(idx) == target {
                    remaining -= 1;
                    if remaining == 0 {
                        return Some(if till { idx.saturating_sub(1) } else { idx });
                    }
                }
                idx += 1;
            }
            None
        }
        Direction::Backward => {
            let mut idx = clamped;
            while idx > line_start {
                idx -= 1;
                if slice.char(idx) == target {
                    remaining -= 1;
                    if remaining == 0 {
                        return Some(if till { idx + 1 } else { idx });
                    }
                }
            }
            None
        }
    }
}

/// Vim `%`: find matching bracket `() [] {} <>`.
pub fn find_matching_bracket(slice: RopeSlice, pos: usize) -> Option<usize> {
    let len = slice.len_chars();
    if len == 0 {
        return None;
    }
    let clamped = pos.min(len - 1);
    let line_idx = slice.char_to_line(clamped);
    let line_end = slice.line_to_char(line_idx) + line_len_no_newline(slice, line_idx);

    // Vim `%` searches forward on the current line if cursor isn't already on a bracket
    let mut start = clamped;
    while start < line_end {
        if matches!(
            slice.char(start),
            '(' | ')' | '[' | ']' | '{' | '}'
        ) {
            break;
        }
        start += 1;
    }
    if start >= line_end {
        return None;
    }

    let (open, close, forward) = match slice.char(start) {
        '(' => ('(', ')', true),
        ')' => ('(', ')', false),
        '[' => ('[', ']', true),
        ']' => ('[', ']', false),
        '{' => ('{', '}', true),
        '}' => ('{', '}', false),
        _ => return None,
    };

    let mut depth = 0usize;
    if forward {
        for idx in start..len {
            let c = slice.char(idx);
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
        }
    } else {
        for idx in (0..=start).rev() {
            let c = slice.char(idx);
            if c == close {
                depth += 1;
            } else if c == open {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
        }
    }
    None
}

/// Vim `}` / `{`: move forward or backward by blank-line separated paragraph.
pub fn move_paragraph(slice: RopeSlice, pos: usize, dir: Direction, count: usize) -> usize {
    let total = effective_line_count(slice);
    if total == 0 || slice.len_chars() == 0 {
        return 0;
    }
    let mut line = slice
        .char_to_line(pos.min(slice.len_chars().saturating_sub(1)))
        .min(total - 1);

    let is_blank = |l: usize| -> bool {
        let s = slice.line_to_char(l);
        let len = line_len_no_newline(slice, l);
        (0..len).all(|i| slice.char(s + i).is_whitespace())
    };

    for _ in 0..count {
        match dir {
            Direction::Forward => {
                while line + 1 < total && is_blank(line) {
                    line += 1;
                }
                while line + 1 < total && !is_blank(line) {
                    line += 1;
                }
            }
            Direction::Backward => {
                while line > 0 && is_blank(line) {
                    line -= 1;
                }
                while line > 0 && !is_blank(line) {
                    line -= 1;
                }
            }
        }
    }
    if dir == Direction::Forward && !is_blank(line) {
        // There is no blank line left: go to the end of the text.
        return line_last_char_idx(slice, line);
    }
    slice.line_to_char(line)
}

/// Move to a 1-indexed line number (`gg` = 1, `G` = last line).
pub fn move_to_line(slice: RopeSlice, one_based_line: usize) -> usize {
    let total = effective_line_count(slice);
    if total == 0 {
        return 0;
    }
    let idx = one_based_line.saturating_sub(1).min(total - 1);
    move_first_non_whitespace(slice, slice.line_to_char(idx))
}

/// Helper to build a Range from moving a range's head.
pub fn extend_or_move(slice: RopeSlice, range: Range, new_pos: usize, extend: bool) -> Range {
    range.put_cursor(slice, new_pos, extend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ropey::Rope;

    #[test]
    fn word_motions() {
        let r = Rope::from_str("let foo_bar = 42;\nhello world\n");
        let s = r.slice(..);
        assert_eq!(move_next_word_start(s, 0, false, 1), 4); // foo_bar
        assert_eq!(move_next_word_start(s, 4, false, 1), 12); // =
        assert_eq!(move_next_word_end(s, 4, false, 1), 10); // 'r'
        assert_eq!(move_prev_word_start(s, 12, false, 1), 4); // 'f'
    }

    #[test]
    fn matching_brackets() {
        let r = Rope::from_str("fn foo(a: (i32, i32)) {}");
        let s = r.slice(..);
        assert_eq!(find_matching_bracket(s, 6), Some(20));
        assert_eq!(find_matching_bracket(s, 20), Some(6));
    }
}
