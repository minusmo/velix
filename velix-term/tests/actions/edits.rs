//! Editing commands of Normal mode.

use crate::harness::Editor;
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    big_d_deletes_to_the_line_end ["normal:D"] "a|bc\nd", "D" => "|a\nd";
    big_c_changes_to_the_line_end ["normal:C"] "a|bc\nd", "Cxy<Esc>" => "ax|y\nd";
    big_y_yanks_the_line ["normal:Y", "normal:p"] "a|b\nc\n", "Yjp" => "ab\nc\n|ab\n";
    x_deletes_characters ["normal:x"] "|abcd", "x2x" => "|d";
    x_stays_on_its_line ["normal:x"] "|ab\nc", "9x" => "|\nc";
    big_x_deletes_before_the_cursor ["normal:X"] "abc|d", "2X" => "a|d";
    s_replaces_a_character_with_text ["normal:s"] "|abc", "sxy<Esc>" => "x|ybc";
    s_with_a_count_replaces_characters ["normal:s"] "|abc", "2sx<Esc>" => "|xc";
    big_s_replaces_the_line ["normal:S"] "a\nb|b\nc\n", "Sx<Esc>" => "a\n|x\nc\n";
    r_replaces_one_character ["normal:r{char}"] "a|bc", "rx" => "a|xc";
    r_with_a_count_replaces_characters ["normal:r{char}"] "|abc", "2rx" => "x|xc";
    big_r_overwrites_text ["normal:R", "replace:{text}", "replace:<Esc>"] "|abcd", "Rxy<Esc>" => "x|ycd";
    big_r_appends_at_the_line_end ["normal:R", "replace:{text}"] "a|b\nc", "Rxyz<Esc>" => "axy|z\nc";
    tilde_toggles_case_and_advances ["normal:~"] "|aBc", "~~" => "Ab|c";
    tilde_with_a_count ["normal:~"] "|aBcd", "3~" => "AbC|d";
    big_j_joins_with_a_space ["normal:J"] "|a\n  b\nc\n", "J" => "a| b\nc\n";
    big_j_with_a_count_joins_lines ["normal:J"] "|a\nb\nc\nd\n", "3J" => "a b| c\nd\n";
    g_big_j_joins_as_is ["normal:gJ"] "|a\n  b\nc\n", "gJ" => "a|  b\nc\n";

    i_inserts_before_the_cursor ["normal:i", "insert:{text}", "insert:<Esc>"] "a|b", "ixy<Esc>" => "ax|yb";
    big_i_inserts_at_the_first_non_blank ["normal:I"] "  ab|c", "Ix<Esc>" => "  |xabc";
    a_appends_after_the_cursor ["normal:a"] "|ab", "ax<Esc>" => "a|xb";
    a_appends_at_the_line_end ["normal:a"] "a|b\nc", "ax<Esc>" => "ab|x\nc";
    big_a_appends_to_the_line ["normal:A"] "|ab\nc", "Ax<Esc>" => "ab|x\nc";
    o_opens_an_indented_line_below ["normal:o"] "  |a\nb\n", "ox<Esc>" => "  a\n  |x\nb\n";
    big_o_opens_an_indented_line_above ["normal:O"] "a\n  |b\n", "Ox<Esc>" => "a\n  |x\n  b\n";

    p_puts_text_after_the_cursor ["normal:p"] "|ab c", "dwp" => "cab| ";
    big_p_puts_text_before_the_cursor ["normal:P"] "ab |c", "xP" => "ab|c ";
    p_puts_lines_below ["normal:p"] "|a\nb\nc\n", "ddp" => "b\n|a\nc\n";
    big_p_puts_lines_above ["normal:P"] "a\n|b\nc\n", "ddP" => "a\n|b\nc\n";
    p_goes_to_the_first_non_blank_of_the_lines ["normal:p"] "  a|b\n", "yyp" => "  ab\n  |ab\n";
    p_puts_text_with_a_line_break_and_stays_at_its_start ["normal:P"] "|ab\ncd\n", "vjyP" => "|ab\ncab\ncd\n";
    p_puts_lines_below_a_last_line_without_a_newline ["normal:p"] "|a\nb", "yyjp" => "a\nb\n|a\n";

    u_undoes_one_change_at_a_time ["normal:u"] "|abc", "xxu" => "|bc";
    u_undoes_a_whole_insert ["normal:u"] "|abc", "ixyz<CR>w<Esc>u" => "|abc";
    ctrl_r_redoes ["normal:<C-r>"] "|abc", "xxuu<C-r>" => "|bc";
    dot_repeats_a_deletion ["normal:."] "|a b c d", "dw.." => "|d";
    dot_repeats_an_insert ["normal:."] "|a\nb\n", "A;<Esc>j." => "a;\nb|;\n";
    dot_repeats_a_change ["normal:."] "|foo foo", "cwbar<Esc>w." => "bar ba|r";
    dot_repeats_an_overwrite ["normal:."] "|abcd", "Rx<Esc>l." => "x|xcd";

    big_x_at_the_line_start_does_nothing ["normal:X"] "a\n|b\n", "X" => "a\n|b\n";
    x_on_an_empty_line_does_nothing ["normal:x"] "|\nb\n", "x" => "|\nb\n";
    big_j_on_the_last_line_does_nothing ["normal:J"] "a\n|b\n", "J" => "a\n|b\n";
    big_d_with_a_count_deletes_lines_below ["normal:D"] "a|b\ncd\nef\n", "2D" => "|a\nef\n";
    r_with_a_count_too_high_does_nothing ["normal:r{char}"] "a|b\n", "3rx" => "a|b\n";
    dot_with_a_count ["normal:."] "|abcdefg\n", "x3." => "|efg\n";
    tilde_at_the_line_end ["normal:~"] "a|b\ncd\n", "~~" => "a|b\ncd\n";
    big_c_with_a_count_changes_lines_below ["normal:C"] "a|b\ncd\nef\n", "2Cx<Esc>" => "a|x\nef\n";
    big_d_with_a_count_deletes_whole_lines ["normal:D"] "|ab\ncd\nef\n", "2D" => "|ef\n";
    big_s_keeps_the_indentation ["normal:S"] "    |b\n", "Sx<Esc>" => "    |x\n";
    dot_with_a_count_replaces_the_count ["normal:."] "|a b c d e f g h\n", "2dw3." => "|f g h\n";
    dot_keeps_its_last_count ["normal:."] "|a b c d e f g h i j k\n", "dw3.." => "|h i j k\n";
    dot_repeats_the_count ["normal:."] "|a b c d e f g h i j k\n", "2dw." => "|e f g h i j k\n";
    dot_with_a_count_deletes_lines ["normal:."] "|a\nb\nc\nd\ne\n", "dd2." => "|d\ne\n";
    dot_with_a_count_indents_lines ["normal:."] "|a\nb\nc\n", ">>j2." => "    a\n    |b\n    c\n";
    dot_with_a_count_joins_lines ["normal:."] "|a\nb\nc\nd\ne\n", "J3." => "a b c| d\ne\n";
    s_replaces_the_last_character_of_a_line ["normal:s"] "a|b\nc\n", "sx<Esc>" => "a|x\nc\n";
    s_types_on_an_empty_line ["normal:s"] "|\nb\n", "sx<Esc>" => "|x\nb\n";
    big_c_types_on_an_empty_line ["normal:C"] "|\nb\n", "Cx<Esc>" => "|x\nb\n";
    big_i_goes_to_the_end_of_a_line_of_spaces ["normal:I"] "|  \n", "Ix<Esc>" => "  |x\n";
    u_leaves_no_selection_behind ["normal:u", "visual-line:d"] "a|b\nc\n", "Vdux" => "|b\nc\n";
    ctrl_r_leaves_no_selection_behind ["normal:<C-r>"] "|abc\n", "vlduvl<Esc>u<C-r>x" => "|\n";
    j_forgets_the_line_end_after_an_edit ["normal:$"] "|abc\nabcd\n", "$xj" => "ab\na|bcd\n";
    j_forgets_the_line_end_after_typing ["normal:$"] "|abc\nabcdef\n", "$ix<Esc>j" => "abxc\nab|cdef\n";
    dot_with_a_count_replaces_a_count_with_a_zero ["normal:."] "|abcdefghijklmnop\n", "10x2." => "|mnop\n";
    dot_with_a_count_replaces_the_count_of_a_case_operator ["normal:."] "|a b c d e f g\n", "gU2www3." => "A B |C D E f g\n";
    big_j_joins_an_empty_line ["normal:J"] "|a\n\nb\n", "J" => "|a\nb\n";
    big_j_on_an_empty_line ["normal:J"] "|\n  b\n", "J" => "|b\n";
    big_j_before_a_closing_parenthesis ["normal:J"] "f(|a\n  )\n", "J" => "f(a|)\n";
    big_j_after_a_space ["normal:J"] "|a \n  b\n", "J" => "a |b\n";
    big_j_joins_a_line_of_spaces ["normal:J"] "|a\n   \nb\n", "J" => "|a\nb\n";
    p_puts_text_on_an_empty_line ["normal:p"] "|ab\n\nc\n", "ywjp" => "ab\na|b\nc\n";
    p_puts_text_at_the_line_end ["normal:p"] "|ab\nc\n", "yw$p" => "aba|b\nc\n";
    big_p_puts_text_on_an_empty_line ["normal:P"] "|ab\n\nc\n", "ywjP" => "ab\na|b\nc\n";
}

crate::scenarios! {
    ["normal:u", "normal:<C-r>"]
    fn undo_and_redo_report_when_there_is_nothing_left() {
        let mut ed = Editor::new("|abc");
        ed.press("u");
        ed.assert_status("Already at oldest change");
        ed.press("xu");
        ed.assert_status("Undo");
        ed.press("<C-r>");
        ed.assert_status("Redo");
        ed.press("<C-r>");
        ed.assert_status("Already at newest change");
        assert_eq!(ed.text(), "bc");
    }

    ["normal:i", "normal:R", "insert:<Esc>", "replace:<Esc>"]
    fn the_status_line_shows_the_mode() {
        let mut ed = Editor::new("|abc");
        assert!(ed.status_line().contains("NORMAL"));
        ed.press("i");
        assert!(ed.status_line().contains("INSERT"));
        ed.press("<Esc>R");
        assert!(ed.status_line().contains("REPLACE"));
        ed.press("<Esc>");
        assert!(ed.status_line().contains("NORMAL"));
        assert_eq!(ed.mode(), Mode::Normal);
    }

    ["normal:{count}", "normal:\"{reg}", "operator:{count}"]
    fn the_status_line_shows_the_unfinished_command() {
        let mut ed = Editor::new("|a b c d");
        ed.press("\"a2d3");
        assert!(ed.status_line().contains("[\"a2d3]"), "{}", ed.status_line());
        ed.press("w");
        assert!(!ed.status_line().contains("[\"a"), "{}", ed.status_line());
    }

    ["normal:<Paste>"]
    fn pasting_into_normal_mode_inserts_the_text() {
        let mut ed = Editor::new("a|b");
        ed.paste("dd\r\nx");
        assert_eq!(ed.text(), "add\nxb");
        assert_eq!(ed.mode(), Mode::Normal);
        ed.press("u");
        assert_eq!(ed.text(), "ab", "a paste is one undo step");

        let mut ed = Editor::new("|a\n|b\n");
        ed.paste("x");
        assert_eq!(ed.text(), "xa\nxb\n", "every cursor gets the text");
    }

    ["operator:<Paste>"]
    fn pasting_after_an_operator_gives_up_on_the_operator() {
        let mut ed = Editor::new("|one two");
        ed.press("d");
        ed.paste("w");
        assert_eq!(ed.text(), "wone two");
        ed.press("w");
        assert_eq!(ed.state(), "wone |two", "nothing is left of the operator");
    }
}
