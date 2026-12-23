use ropey::RopeSlice;

use crate::movement::{categorize_char, effective_line_count, line_len_no_newline, CharCategory};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextObjectType {
    Inside,
    Around,
}

/// `iw` / `aw` / `iW` / `aW`
pub fn word_object(
    slice: RopeSlice,
    pos: usize,
    obj_type: TextObjectType,
    long: bool,
) -> Option<(usize, usize)> {
    let len = slice.len_chars();
    if len == 0 {
        return None;
    }
    let pos = pos.min(len - 1);
    let cat = categorize_char(slice.char(pos));

    let same_class = |c: char| -> bool {
        let cc = categorize_char(c);
        if long {
            match cat {
                CharCategory::Whitespace => cc == CharCategory::Whitespace,
                CharCategory::Eol => cc == CharCategory::Eol,
                _ => cc != CharCategory::Whitespace && cc != CharCategory::Eol,
            }
        } else {
            cc == cat
        }
    };

    let mut start = pos;
    while start > 0 && same_class(slice.char(start - 1)) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < len && same_class(slice.char(end)) {
        end += 1;
    }

    if obj_type == TextObjectType::Around && cat != CharCategory::Whitespace {
        let mut trail_end = end;
        while trail_end < len && categorize_char(slice.char(trail_end)) == CharCategory::Whitespace {
            trail_end += 1;
        }
        if trail_end > end {
            end = trail_end;
        } else {
            while start > 0 && categorize_char(slice.char(start - 1)) == CharCategory::Whitespace {
                start -= 1;
            }
        }
    }

    Some((start, end))
}

/// Paired delimiters: `()`, `{}`, `[]`, `<>` with proper nesting depth.
pub fn surround_pair_object(
    slice: RopeSlice,
    pos: usize,
    open: char,
    close: char,
    obj_type: TextObjectType,
) -> Option<(usize, usize)> {
    let len = slice.len_chars();
    if len == 0 {
        return None;
    }
    let pos = pos.min(len - 1);

    // Find enclosing opening delimiter scanning backward.
    let mut open_idx = None;
    let mut depth = 0usize;
    for i in (0..=pos).rev() {
        let c = slice.char(i);
        if c == close && i != pos {
            depth += 1;
        } else if c == open {
            if depth == 0 {
                open_idx = Some(i);
                break;
            } else {
                depth -= 1;
            }
        }
    }

    // If not inside a pair, look forward on the same line (like Vim's `ci(` convenience!)
    let open_pos = match open_idx {
        Some(idx) => idx,
        None => {
            let line = slice.char_to_line(pos);
            let line_end = slice.line_to_char(line) + line_len_no_newline(slice, line);
            let mut found = None;
            for i in pos..line_end {
                if slice.char(i) == open {
                    found = Some(i);
                    break;
                }
            }
            found?
        }
    };

    // Match closing delimiter forward
    let mut depth = 0usize;
    let mut close_pos = None;
    for i in open_pos..len {
        let c = slice.char(i);
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                close_pos = Some(i);
                break;
            }
        }
    }
    let close_pos = close_pos?;

    match obj_type {
        TextObjectType::Inside => Some((open_pos + 1, close_pos)),
        TextObjectType::Around => Some((open_pos, close_pos + 1)),
    }
}

/// Quote text objects: `i"`/`a"`, `i'`/`a'`, ``i` ``/``a` `` (line-scoped with `\` escape support).
pub fn quote_object(
    slice: RopeSlice,
    pos: usize,
    quote: char,
    obj_type: TextObjectType,
) -> Option<(usize, usize)> {
    let len = slice.len_chars();
    if len == 0 {
        return None;
    }
    let pos = pos.min(len - 1);
    let line = slice.char_to_line(pos);
    let line_start = slice.line_to_char(line);
    let line_end = line_start + line_len_no_newline(slice, line);

    // Collect unescaped quote indices on the current line.
    let mut quotes = Vec::new();
    let mut escaped = false;
    for i in line_start..line_end {
        let c = slice.char(i);
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if c == quote {
            quotes.push(i);
        }
    }

    if quotes.len() < 2 {
        return None;
    }

    // Pair quotes consecutively: (q[0], q[1]), (q[2], q[3]), ...
    // Find pair enclosing `pos`, or the first pair starting at/after `pos` (Vim behavior!).
    let mut chosen = None;
    for pair in quotes.chunks_exact(2) {
        let (a, b) = (pair[0], pair[1]);
        if pos >= a && pos <= b {
            chosen = Some((a, b));
            break;
        }
        if a > pos && chosen.is_none() {
            chosen = Some((a, b));
            break;
        }
    }
    let (a, b) = chosen?;

    match obj_type {
        TextObjectType::Inside => Some((a + 1, b)),
        TextObjectType::Around => Some((a, b + 1)),
    }
}

/// Paragraph text object: `ip` / `ap`.
pub fn paragraph_object(
    slice: RopeSlice,
    pos: usize,
    obj_type: TextObjectType,
) -> Option<(usize, usize)> {
    let total = effective_line_count(slice);
    if total == 0 || slice.len_chars() == 0 {
        return None;
    }
    let cur_line = slice
        .char_to_line(pos.min(slice.len_chars().saturating_sub(1)))
        .min(total - 1);

    let is_blank = |l: usize| -> bool {
        let s = slice.line_to_char(l);
        let len = line_len_no_newline(slice, l);
        (0..len).all(|i| slice.char(s + i).is_whitespace())
    };

    let cur_blank = is_blank(cur_line);
    let mut start_line = cur_line;
    while start_line > 0 && is_blank(start_line - 1) == cur_blank {
        start_line -= 1;
    }
    let mut end_line = cur_line;
    while end_line + 1 < total && is_blank(end_line + 1) == cur_blank {
        end_line += 1;
    }

    if obj_type == TextObjectType::Around && !cur_blank {
        let orig_end = end_line;
        while end_line + 1 < total && is_blank(end_line + 1) {
            end_line += 1;
        }
        if end_line == orig_end {
            while start_line > 0 && is_blank(start_line - 1) {
                start_line -= 1;
            }
        }
    }

    let start_char = slice.line_to_char(start_line);
    let end_char = if end_line + 1 < slice.len_lines() {
        slice.line_to_char(end_line + 1)
    } else {
        slice.len_chars()
    };
    Some((start_char, end_char))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ropey::Rope;

    #[test]
    fn quote_and_paren_objects() {
        let r = Rope::from_str(r#"let x = foo("hello \"world\"", (1 + 2));"#);
        let s = r.slice(..);

        // Inside quotes
        let (a, b) = quote_object(s, 15, '"', TextObjectType::Inside).unwrap();
        assert_eq!(s.slice(a..b).to_string(), r#"hello \"world\""#);

        // Inside nested parens
        let (a, b) = surround_pair_object(s, 33, '(', ')', TextObjectType::Inside).unwrap();
        assert_eq!(s.slice(a..b).to_string(), "1 + 2");

        // Outer parens from position inside string
        let (a, b) = surround_pair_object(s, 15, '(', ')', TextObjectType::Around).unwrap();
        assert_eq!(s.slice(a..b).to_string(), r#"("hello \"world\"", (1 + 2))"#);
    }
}
