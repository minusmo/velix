//! Selecting in the Visual modes, and what can be done with a selection.

use crate::catalog::{MOTIONS, TEXT_OBJECTS};
use crate::harness::{covering, Editor};
use crate::{motions, motions_ast, operators};
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    v_selects_the_character_under_the_cursor ["normal:v"] "a|bc", "v" => "a«b|»c";
    big_v_selects_the_line ["normal:V"] "a\nb|b\nc\n", "V" => "a\n«bb\n|»c\n";
    ctrl_v_selects_a_block ["normal:<C-v>"] "a|bc\nabc\n", "<C-v>jl" => "a«bc|»\na«bc|»\n";
    v_again_ends_the_selection ["visual:v"] "a|bcd", "vlv" => "ab|cd";
    big_v_again_ends_the_selection ["visual-line:V"] "a|b\ncd\n", "VjV" => "ab\nc|d\n";
    escape_ends_the_selection ["visual:<Esc>"] "a|bcd", "vl<Esc>" => "ab|cd";
    escape_ends_a_line_selection ["visual-line:<Esc>"] "a|b\ncd\n", "Vj<Esc>" => "ab\nc|d\n";
    v_switches_to_lines ["visual:V"] "a|b\ncd\n", "vV" => "«ab\n|»cd\n";
    v_switches_to_a_block ["visual:<C-v>"] "a|bc\nabc\n", "vj<C-v>" => "a«b|»c\na«b|»c\n";
    lines_switch_to_characters ["visual-line:v"] "a|b\ncd\n", "Vjv" => "a«b\ncd|»\n";
    lines_switch_to_a_block ["visual-line:<C-v>"] "a|bc\nabc\n", "Vj<C-v>" => "a«b|»c\na«b|»c\n";
    a_block_switches_to_characters ["visual-block:v"] "a|bc\nabc\n", "<C-v>jv" => "a«bc\nab|»c\n";
    a_block_switches_to_lines ["visual-block:V"] "a|bc\nabc\n", "<C-v>jV" => "«abc\nabc\n|»";
    gv_selects_again ["normal:gv"] "a|bcd\n", "vl<Esc>0gv" => "a«bc|»d\n";
    gv_selects_the_block_again ["normal:gv"] "a|bc\nabc\n", "<C-v>j<Esc>gvl" => "a«bc|»\na«bc|»\n";
    gv_swaps_with_the_last_selection ["visual:gv"] "|abcd\n", "vl<Esc>$vgv" => "«ab|»cd\n";
    gv_from_lines_selects_the_last_selection ["visual-line:gv"] "|abcd\n", "vl<Esc>$Vgv" => "«ab|»cd\n";
    gv_from_a_block_selects_the_last_selection ["visual-block:gv"] "|abcd\n", "vl<Esc>$<C-v>gv" => "«ab|»cd\n";
    o_goes_to_the_other_end ["visual:o"] "a|bcde", "vloh" => "«|abc»de";
    o_goes_to_the_other_end_of_lines ["visual-line:o"] "a\n|b\nc\n", "Vjok" => "«|a\nb\nc\n»";
    o_goes_to_the_other_corner ["visual-block:o"] "a|bcd\nabcd\n", "<C-v>jlohh" => "«|abc»d\n«|abc»d\n";

    d_deletes_the_selection ["visual:d"] "a|bcd", "vld" => "a|d";
    d_deletes_the_lines ["visual-line:d"] "a\n|b\nc\nd\n", "Vjd" => "a\n|d\n";
    x_deletes_the_selection ["visual:x"] "a|bcd", "vlx" => "a|d";
    x_deletes_the_lines ["visual-line:x"] "a\nb|b\n", "Vx" => "|a\n";
    c_changes_the_selection ["visual:c"] "a|bcd", "vlcx<Esc>" => "a|xd";
    c_changes_the_lines ["visual-line:c"] "a\n|b\nc\nd\n", "Vjcx<Esc>" => "a\n|x\nd\n";
    y_yanks_the_selection ["visual:y"] "a|bcd", "vly$p" => "abcdb|c";
    y_yanks_the_lines ["visual-line:y"] "|a\nb\n", "Vyjp" => "a\nb\n|a\n";
    big_y_yanks_whole_lines ["visual:Y"] "a|bc\nd\n", "vYjp" => "abc\nd\n|abc\n";
    big_y_yanks_the_selected_lines ["visual-line:Y"] "|a\nb\nc\n", "VjYGp" => "a\nb\nc\n|a\nb\n";
    indent_shifts_the_selected_lines ["visual:>"] "a|b\ncd\ne\n", "vj>" => "    |ab\n    cd\ne\n";
    indent_shifts_the_lines ["visual-line:>"] "a|b\ncd\ne\n", "Vj>" => "    |ab\n    cd\ne\n";
    dedent_shifts_the_selected_lines ["visual:<lt>"] "      a|b\n    cd\n", "vj<lt>" => "  |ab\ncd\n";
    dedent_shifts_the_lines ["visual-line:<lt>"] "      a|b\n    cd\n", "Vj<lt>" => "  |ab\ncd\n";
    tilde_toggles_the_selection ["visual:~"] "a|bCd", "vl~" => "a|Bcd";
    tilde_toggles_the_lines ["visual-line:~"] "a|bC\nd\n", "V~" => "|ABc\nd\n";
    u_lowercases_the_selection ["visual:u"] "A|BCD", "vlu" => "A|bcD";
    u_lowercases_the_lines ["visual-line:u"] "A|B\nC\n", "Vu" => "|ab\nC\n";
    big_u_uppercases_the_selection ["visual:U"] "a|bcd", "vlU" => "a|BCd";
    big_u_uppercases_the_lines ["visual-line:U"] "a|b\nc\n", "VU" => "|AB\nc\n";
    gu_lowercases_the_selection ["visual:gu"] "A|BCD", "vlgu" => "A|bcD";
    gu_lowercases_the_lines ["visual-line:gu"] "A|B\nC\n", "Vgu" => "|ab\nC\n";
    big_gu_uppercases_the_selection ["visual:gU"] "a|bcd", "vlgU" => "a|BCd";
    big_gu_uppercases_the_lines ["visual-line:gU"] "a|b\nc\n", "VgU" => "|AB\nc\n";
    g_tilde_toggles_the_selection ["visual:g~"] "a|bCd", "vlg~" => "a|Bcd";
    g_tilde_toggles_the_lines ["visual-line:g~"] "a|bC\nd\n", "Vg~" => "|ABc\nd\n";
    j_joins_the_selected_lines ["visual:J"] "|a\n  b\nc\nd\n", "vjjJ" => "a b| c\nd\n";
    j_joins_the_lines ["visual-line:J"] "|a\n  b\nc\nd\n", "VjjJ" => "a b| c\nd\n";
    j_joins_the_lines_of_a_block ["visual-block:J"] "|a\n  b\nc\nd\n", "<C-v>jjJ" => "a b| c\nd\n";
    g_big_j_joins_the_selected_lines_as_is ["visual:gJ"] "|a\n  b\nc\n", "vjgJ" => "a|  b\nc\n";
    g_big_j_joins_the_lines_as_is ["visual-line:gJ"] "|a\n  b\nc\n", "VjgJ" => "a|  b\nc\n";
    g_big_j_joins_the_lines_of_a_block_as_is ["visual-block:gJ"] "|a\n  b\nc\n", "<C-v>jgJ" => "a|  b\nc\n";
    p_replaces_the_selection ["visual:p"] "|ab cd", "yiwwvep" => "ab a|b";
    big_p_replaces_the_selection ["visual:P"] "|ab cd", "yiwwveP" => "ab a|b";
    p_replaces_the_lines ["visual-line:p"] "|a\nb\nc\n", "yyjVp" => "a\n|a\nc\n";
    big_p_replaces_the_lines ["visual-line:P"] "|a\nb\nc\n", "yyjVP" => "a\n|a\nc\n";
    p_replaces_a_selection_with_lines ["visual:p"] "|ab\ncde\n", "yyjlvp" => "ab\nc\n|ab\ne\n";
    p_replaces_lines_with_text ["visual-line:p"] "|ab\ncd\ne\n", "yiwjVp" => "ab\n|ab\ne\n";
    a_register_is_used_with_a_selection ["visual:\"{reg}"] "|ab cd", "ve\"aywve\"ap" => "ab a|b";
    a_register_is_used_with_lines ["visual-line:\"{reg}"] "|a\nb\n", "V\"ayjV\"ap" => "a\n|a\n";

    r_replaces_the_selection ["visual:r{char}"] "a|bcd\n", "vlrd" => "a|ddd\n";
    r_replaces_the_lines ["visual-line:r{char}"] "ab|cd\nef\ng\n", "Vjrx" => "|xxxx\nxx\ng\n";
    r_keeps_the_line_breaks ["visual:r{char}"] "a|bcd\n\nefgh\n", "vjjrx" => "a|xxx\n\nxxgh\n";
    r_replaces_an_upward_selection ["visual:r{char}"] "abcd\nefgh\n|ij\n", "vkrx" => "abcd\n|xxxx\nxj\n";
    r_after_a_selected_line_end_keeps_it ["visual:r{char}"] "a|bcd\nef\n", "v$rx" => "a|xxx\nef\n";
    r_on_an_empty_line_does_nothing ["visual:r{char}"] "|\nab\n", "vrx" => "|\nab\n";
    r_ignores_a_count_with_a_selection ["visual:r{char}"] "|abcd\n", "vl3rx" => "|xxcd\n";
    r_replaces_wide_characters ["visual:r{char}"] "|가나다\n", "vlrx" => "|xx다\n";
    r_takes_a_wide_character ["visual:r{char}"] "a|bcd\n", "vlr가" => "a|가가d\n";
    r_on_a_selection_is_one_undo_step ["visual:r{char}", "normal:u"] "a|bcd\nefgh\n", "vjrxu" => "a|bcd\nefgh\n";
    gv_selects_the_replaced_text ["visual:r{char}", "normal:gv"] "a|bcd\n", "vlrxgv~" => "a|XXd\n";
    r_on_a_selection_keeps_the_register ["visual:r{char}", "normal:p"] "|abcd\nefgh\n", "yiwjvlrxp" => "abcd\nxabc|dxgh\n";

    c_keeps_the_indentation_of_the_lines ["visual-line:c"] "    |b\n  c\nd\n", "Vjcx<Esc>" => "    |x\nd\n";
    d_on_an_empty_last_line_stays_in_the_text ["visual:d"] "ab\n|\n", "vdx" => "|a\n";

    keys_after_an_unsupported_operator_leave_the_selection_alone ["visual-line:=", "operator:d"] "|a\nb\n\nc\n", "vip=dd" => "|b\n\nc\n";
    an_unsupported_operator_goes_to_the_start_of_the_selection ["visual-line:gc"] "a\nb\n|c\n", "Vkgc" => "a\n|b\nc\n";
    an_unsupported_operator_is_not_repeated ["visual:=", "visual:gq", "normal:."] "|abcd\n", "xvl=vlgq." => "|cd\n";
    gv_selects_again_after_an_unsupported_operator ["visual:g?", "normal:gv"] "a|bcd\n", "vlg?gv" => "a«bc|»d\n";
    a_shell_filter_can_be_given_up ["visual:!", "command:<Esc>"] "a|bcd\n", "vl!so<Esc>x" => "a|cd\n";
}

pub mod blocks {
    //! What operators do with a block. Vim leaves one cursor, Velix one per line.
    crate::cases! {
        in "a.txt";
        ctrl_v_again_ends_the_selection ["visual-block:<C-v>"] "a|bc\nabc\n", "<C-v>j<C-v>" => "a|bc\na|bc\n";
        escape_ends_the_selection ["visual-block:<Esc>"] "a|bc\nabc\n", "<C-v>j<Esc>" => "a|bc\na|bc\n";
        d_deletes_the_block ["visual-block:d"] "a|bcd\nabcd\n", "<C-v>jld" => "a|d\na|d\n";
        x_deletes_the_block ["visual-block:x"] "a|bcd\nabcd\n", "<C-v>jlx" => "a|d\na|d\n";
        c_changes_every_line ["visual-block:c"] "a|bcd\nabcd\n", "<C-v>jlcx<Esc>" => "a|xd\na|xd\n";
        big_i_inserts_before_the_block ["visual-block:I"] "a|bc\nabc\n", "<C-v>jIx<Esc>" => "a|xbc\na|xbc\n";
        big_a_appends_after_the_block ["visual-block:A"] "a|bc\nabc\n", "<C-v>jAx<Esc>" => "ab|xc\nab|xc\n";
        y_yanks_the_block ["visual-block:y"] "|ab\ncd\n", "<C-v>jy<Esc>$<A-j>p" => "ab|a\ncd|c\n";
        big_y_yanks_the_lines_of_the_block ["visual-block:Y"] "|ab\ncd\ne\n", "<C-v>jY<Esc>Gp" => "ab\ncd\ne\n|ab\ncd\n";
        indent_shifts_the_lines_of_the_block ["visual-block:>"] "|a\nb\nc\n", "<C-v>j>" => "    |a\n    |b\nc\n";
        dedent_shifts_the_lines_of_the_block ["visual-block:<lt>"] "    |a\n    b\n", "<C-v>j<lt>" => "|a\n|b\n";
        tilde_toggles_the_block ["visual-block:~"] "a|bC\nabC\n", "<C-v>jl~" => "a|Bc\na|Bc\n";
        u_lowercases_the_block ["visual-block:u"] "A|BC\nABC\n", "<C-v>ju" => "A|bC\nA|bC\n";
        big_u_uppercases_the_block ["visual-block:U"] "a|bc\nabc\n", "<C-v>jU" => "a|Bc\na|Bc\n";
        gu_lowercases_the_block ["visual-block:gu"] "A|BC\nABC\n", "<C-v>jgu" => "A|bC\nA|bC\n";
        big_gu_uppercases_the_block ["visual-block:gU"] "a|bc\nabc\n", "<C-v>jgU" => "a|Bc\na|Bc\n";
        g_tilde_toggles_the_block ["visual-block:g~"] "a|bC\nabC\n", "<C-v>jlg~" => "a|Bc\na|Bc\n";
        r_replaces_the_block ["visual-block:r{char}"] "a|bcd\nefgh\n", "<C-v>jlrx" => "a|xxd\ne|xxh\n";
        r_leaves_lines_that_the_block_does_not_reach ["visual-block:r{char}"] "a|bcd\ne\n\nijkl\n", "<C-v>jjjlrx" => "a|xxd\ne\n\ni|xxl\n";
        r_replaces_what_a_short_line_has_of_the_block ["visual-block:r{char}"] "a|bcd\nef\nijkl\n", "<C-v>jjlrx" => "a|xxd\ne|x\ni|xxl\n";
        p_replaces_every_line_of_the_block ["visual-block:p"] "|xy\nabc\nabc\n", "yiwj<C-v>jlp" => "xy\nx|yc\nx|yc\n";
        big_p_replaces_every_line_of_the_block ["visual-block:P"] "|xy\nabc\nabc\n", "yiwj<C-v>jlP" => "xy\nx|yc\nx|yc\n";
        a_register_is_used_with_a_block ["visual-block:\"{reg}"] "|x\nab\nab\n", "\"ayiwj<C-v>j\"ap" => "x\n|xb\n|xb\n";

        d_skips_lines_shorter_than_the_block ["visual-block:d"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jld" => "ab|ef\n\na\nab\na|b\ngh|kl\n";
        x_skips_lines_shorter_than_the_block ["visual-block:x"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jlx" => "ab|ef\n\na\nab\na|b\ngh|kl\n";
        big_u_skips_lines_shorter_than_the_block ["visual-block:U"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jlU" => "ab|CDef\n\na\nab\nab|C\ngh|IJkl\n";
        y_skips_lines_shorter_than_the_block ["visual-block:y", "normal:P"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jlyP" => "abc|dcdef\n\na\nab\nab|cc\nghi|jijkl\n";
        escape_leaves_no_cursor_on_shorter_lines ["visual-block:<Esc>"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jl<Esc>" => "abc|def\n\na\nab\nab|c\nghi|jkl\n";
        c_skips_lines_that_end_before_the_block ["visual-block:c"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jlcX<Esc>" => "ab|Xef\n\na\nab|X\nab|X\ngh|Xkl\n";
        big_i_skips_lines_that_end_before_the_block ["visual-block:I"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jlIX<Esc>" => "ab|Xcdef\n\na\nab|X\nab|Xc\ngh|Xijkl\n";
        big_i_inserts_on_empty_lines_in_the_first_column ["visual-block:I"] "|ab\n\nc\n", "<C-v>jjIX<Esc>" => "|Xab\n|X\n|Xc\n";
        big_a_fills_shorter_lines_with_spaces ["visual-block:A"] "ab|cdef\n\na\nab\nabc\nghijkl\n", "<C-v>5jlAX<Esc>" => "abcd|Xef\n    |X\na   |X\nab  |X\nabc |X\nghij|Xkl\n";
        big_a_fills_empty_lines_with_spaces ["visual-block:A"] "|\n\n", "<C-v>jAX<Esc>" => " |X\n |X\n";
        big_a_without_text_fills_nothing ["visual-block:A", "insert:<Esc>"] "ab|cd\na\n\nabcd\n", "<C-v>3jA<Esc>" => "ab|cd\n|a\n|\nab|cd\n";
        p_skips_lines_that_end_before_the_block ["visual-block:p"] "|XY\nabcdef\n\na\nab\nabc\nghijkl\n", "yiwj2l<C-v>5jlp" => "XY\nabX|Yef\n\na\nabX|Y\nabX|Y\nghX|Ykl\n";

        dollar_selects_up_to_the_end_of_every_line ["visual-block:$", "visual-block:d"] "ab|cdef\na\nabc\n", "<C-v>jj$d" => "a|b\na\na|b\n";
        dollar_goes_on_to_the_line_ends_with_j ["visual-block:$", "visual-block:j"] "ab|cd\nabcdef\nabc\n", "<C-v>$jjd" => "a|b\na|b\na|b\n";
        dollar_before_the_block_selects_to_the_line_ends ["normal:$", "visual-block:j"] "|ab\nabcd\na\nabc\n", "$<C-v>3jd" => "|a\n|a\na\n|a\n";
        dollar_on_a_shorter_line_moves_the_left_edge ["visual-block:$", "visual-block:d"] "abc|def\na\n", "<C-v>j$d" => "|a\na\n";
        d_skips_the_shorter_line_that_the_cursor_is_on ["visual-block:j", "visual-block:d"] "abc|def\nab\nabcdef\n", "<C-v>jd" => "ab|ef\nab\nabcdef\n";
        d_goes_up_to_the_shorter_line_that_the_cursor_is_on ["visual-block:l", "visual-block:d"] "a|bcdef\nab\n", "<C-v>lljd" => "a|def\n|a\n";
        escape_on_a_shorter_line_leaves_the_cursor_there ["visual-block:<Esc>"] "abc|def\nab\n", "<C-v>j<Esc>" => "ab|cdef\na|b\n";
        o_keeps_a_block_with_a_corner_on_a_shorter_line ["visual-block:o", "visual-block:d"] "abc|def\nab\nabcdef\n", "<C-v>jod" => "ab|ef\nab\nabcdef\n";
        o_goes_back_to_the_column_of_the_corner ["visual-block:o", "visual-block:U"] "|d\nabc\n", "<C-v>jlkoU" => "|D\nabc\n";
        gv_selects_a_block_with_a_corner_on_a_shorter_line ["normal:gv", "visual-block:d"] "abc|def\nab\n", "<C-v>j<Esc>gggvd" => "ab|ef\nab\n";
        gv_selects_up_to_the_line_ends_again ["normal:gv", "visual-block:d"] "ab|cdef\nabc\n", "<C-v>j$<Esc>gggvd" => "a|b\na|b\n";
        h_after_dollar_ends_the_block_at_the_cursor ["visual-block:$", "visual-block:h"] "ab|cdef\na\nabc\n", "<C-v>jj$hAX<Esc>" => "abc|Xdef\na  |X\nabc|X\n";
        big_a_after_dollar_appends_to_every_line ["visual-block:$", "visual-block:A"] "ab|cdef\n\na\nabc\n", "<C-v>3j$AX<Esc>" => "abcdef|X\n|X\na|X\nabc|X\n";
    }
}

pub const MODES: [(&str, &str, Mode); 3] = [
    ("visual", "v", Mode::Visual),
    ("visual-line", "V", Mode::VisualLine),
    ("visual-block", "<C-v>", Mode::VisualBlock),
];

/// Operators that Velix does not have yet.
const UNSUPPORTED: [&str; 7] = ["=", "!", "gq", "gw", "gc", "g?", "zf"];

/// Actions covered by the tests below that run in every Visual mode.
pub fn claims() -> Vec<String> {
    let mut claims = Vec::new();
    for (context, ..) in MODES {
        claims.extend(motion_claims(context));
        claims.extend(object_claims(context));
        claims.extend(UNSUPPORTED.map(|operator| format!("{context}:{operator}")));
    }
    claims
}

fn motion_claims(context: &str) -> Vec<String> {
    let extra = ["m{mark}"];
    MOTIONS.iter().chain(&extra).map(|m| format!("{context}:{m}")).collect()
}

fn object_claims(context: &str) -> Vec<String> {
    TEXT_OBJECTS
        .iter()
        .flat_map(|o| [format!("{context}:i{o}"), format!("{context}:a{o}")])
        .collect()
}

/// `text` with everything from the cursor of `before` to that of `after` selected. After `$` a
/// block goes on `to_line_ends`.
pub fn selected(mode: Mode, before: &str, after: &str, to_line_ends: bool) -> String {
    let anchor = before.chars().position(|c| c == '|').unwrap();
    let head = after.chars().position(|c| c == '|').unwrap();
    let text: Vec<char> = before.chars().filter(|c| *c != '|').collect();
    let line_start = |pos: usize| text[..pos].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
    let line_end = |pos: usize| text[pos..].iter().position(|c| *c == '\n').map_or(text.len(), |p| pos + p);
    let (lo, hi) = (anchor.min(head), anchor.max(head));
    let column = |pos: usize| pos - line_start(pos);
    let head_column = if to_line_ends { column(line_end(head)) } else { column(head) };
    let backward = match mode {
        Mode::VisualBlock => head_column < column(anchor) && !to_line_ends,
        _ => head < anchor,
    };
    let mut ranges = Vec::new();
    match mode {
        Mode::Visual => ranges.push((lo, (hi + 1).min(text.len()))),
        Mode::VisualLine => ranges.push((line_start(lo), (line_end(hi) + 1).min(text.len()))),
        _ => {
            let (left, right) = (column(anchor).min(head_column), column(anchor).max(head_column));
            let mut start = line_start(lo);
            while start <= hi {
                let end = line_end(start);
                // Shorter lines are not in the block.
                if start + left <= end {
                    let to = if to_line_ends { end } else { (start + right + 1).min(end) };
                    ranges.push((start + left, to));
                }
                start = end + 1;
            }
        }
    }
    let mut out = String::new();
    for pos in 0..=text.len() {
        for &(from, to) in &ranges {
            if to == pos && from < to {
                out.push_str(if backward { "»" } else { "|»" });
            }
        }
        for &(from, to) in &ranges {
            if from == pos {
                out.push_str(match (from < to, backward) {
                    (false, _) => "|",
                    (true, true) => "«|",
                    (true, false) => "«",
                });
            }
        }
        out.extend(text.get(pos));
    }
    out
}

/// A motion selects up to where it goes in Normal mode, which `motions.rs` checks.
#[test]
fn every_motion_extends_the_selection() {
    for (context, start, mode) in MODES {
        covering(motion_claims(context), || {
            let cases = motions::CASE_DATA.iter().chain(motions_ast::CASE_DATA);
            for (file, before, keys, after) in cases {
                let edits = keys.contains('O') || keys.starts_with(['d', 'c', 'v']);
                if edits {
                    continue;
                }
                let mut ed = Editor::with_file(file, before);
                ed.press(start);
                ed.press(keys);
                assert_eq!(ed.mode(), mode);
                let to_line_ends = keys
                    .rsplit_once('$')
                    .is_some_and(|(_, rest)| rest.chars().all(|c| "jk".contains(c)));
                let expected = selected(mode, before, after, to_line_ends);
                assert_eq!(ed.state(), expected, "{start}{keys} on {before:?}");
            }
        });
    }
}

/// Selecting an object and deleting it is the same as deleting it with an operator, which
/// `operators.rs` checks.
#[test]
fn every_text_object_can_be_selected() {
    for (context, start, _) in MODES {
        covering(object_claims(context), || {
            let cases = operators::CASE_DATA.iter().chain(motions_ast::CASE_DATA);
            for (file, before, keys, _) in cases {
                let Some(object) = ["d", "c"].iter().find_map(|op| keys.strip_prefix(op)) else {
                    continue;
                };
                if !object.starts_with(['i', 'a']) {
                    continue;
                }
                let object = if object.starts_with("i<lt>") || object.starts_with("a<lt>") {
                    &object[..5]
                } else {
                    &object[..2]
                };
                let mut expected = Editor::with_file(file, before);
                expected.press(&format!("d{object}"));
                let mut ed = Editor::with_file(file, before);
                if expected.text() == ed.text() {
                    // There is nothing to select, so the selection stays as it is.
                    ed.press(start);
                    let selected = ed.state();
                    ed.press(object);
                    assert_eq!(ed.state(), selected, "{start}{object} on {before:?}");
                    continue;
                }
                ed.press(&format!("{start}{object}d"));
                // Vim, too, leaves the cursor in another column after deleting whole lines.
                let (line, expected_line) = (ed.cursor().0, expected.cursor().0);
                assert_eq!((ed.text(), line), (expected.text(), expected_line), "{start}{object}d on {before:?}");
            }
        });
    }
}

#[test]
fn an_unsupported_operator_ends_the_selection_and_says_so() {
    let selections = [("vj", "a|bc\nabc\n"), ("Vj", "|abc\nabc\n"), ("<C-v>jl", "a|bc\na|bc\n")];
    for ((context, ..), (select, after)) in MODES.into_iter().zip(selections) {
        for operator in UNSUPPORTED {
            covering([format!("{context}:{operator}")], || {
                let keys = format!("{select}{operator}");
                let mut ed = Editor::new("a|bc\nabc\n");
                ed.press(&keys);
                if operator == "!" {
                    assert_eq!(ed.mode(), Mode::Command, "after {keys}");
                    assert!(ed.command_line().starts_with(":!█"), "{}", ed.command_line());
                    ed.press("dd<CR>");
                    ed.assert_status("Unknown command: :!dd");
                } else {
                    ed.assert_status(&format!("{operator} is not supported yet"));
                }
                assert_eq!((ed.state(), ed.mode()), (after.into(), Mode::Normal), "after {keys}");
            });
        }
    }
}

crate::scenarios! {
    ["visual-block:A", "normal:u"]
    fn what_a_block_append_fills_in_is_undone_with_the_text() {
        let mut ed = Editor::new("|xabcd\na\nabcd\n");
        ed.press("xll<C-v>jjAX<Esc>");
        assert_eq!(ed.text(), "abcXd\na  X\nabcXd\n");
        ed.press("u");
        assert_eq!(ed.text(), "abcd\na\nabcd\n");
        ed.press("<Esc>0ll<C-v>jjA<Esc>u");
        assert_eq!(ed.text(), "xabcd\na\nabcd\n", "nothing was typed, so there is nothing else to undo");
    }
}
