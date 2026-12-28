//! Several cursors at once, and selecting along the syntax tree.

use crate::harness::Editor;
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    ctrl_n_selects_the_word_and_then_the_next_one ["normal:<C-n>", "visual:<C-n>"] "f|oo bar foo foo", "<C-n><C-n>" => "«foo|» bar «foo|» foo";
    ctrl_n_wraps_around ["visual:<C-n>"] "foo bar f|oo", "<C-n><C-n>" => "«foo|» bar «foo|»";
    ctrl_n_stops_when_everything_is_selected ["visual:<C-n>"] "f|oo foo", "<C-n><C-n><C-n>" => "«foo|» «foo|»";
    ctrl_n_looks_for_the_selected_text ["visual:<C-n>"] "|ab abc ab", "vl<C-n><C-n>" => "«ab|» «ab|»c «ab|»";
    ctrl_n_edits_all_occurrences ["visual:<C-n>"] "|foo bar foo", "<C-n><C-n>cnew<Esc>" => "ne|w bar ne|w";
    ctrl_n_looks_for_the_selected_lines ["visual-line:<C-n>"] "|a\nb\na\n", "V<C-n>" => "«a\n|»b\n«a\n|»";
    ctrl_n_looks_for_the_selected_block ["visual-block:<C-n>"] "|ab\nab\n", "<C-v>l<C-n>" => "«ab|»\n«ab|»\n";

    alt_j_adds_a_cursor_below ["normal:<A-j>"] "a|b\ncd\nef\n", "<A-j><A-j>" => "a|b\nc|d\ne|f\n";
    alt_k_adds_a_cursor_above ["normal:<A-k>"] "ab\ncd\ne|f\n", "<A-k><A-k>" => "a|b\nc|d\ne|f\n";
    alt_j_edits_every_line ["normal:<A-j>"] "|a\nb\n", "<A-j>Ax<Esc>" => "a|x\nb|x\n";
    alt_j_selects_the_same_columns_below ["visual:<A-j>"] "a|bcd\nabcd\n", "vl<A-j>" => "a«bc|»d\na«bc|»d\n";
    alt_k_selects_the_same_columns_above ["visual:<A-k>"] "abcd\na|bcd\n", "vl<A-k>" => "a«bc|»d\na«bc|»d\n";
    alt_j_selects_the_line_below ["visual-line:<A-j>"] "|a\nb\nc\n", "V<A-j>d" => "|c\n";
    alt_k_selects_the_line_above ["visual-line:<A-k>"] "a\nb\n|c\n", "V<A-k>d" => "|a\n";
    alt_j_makes_the_block_longer ["visual-block:<A-j>"] "a|bc\nabc\nabc\n", "<C-v>j<A-j>d" => "a|c\na|c\na|c\n";
    alt_k_makes_the_block_longer ["visual-block:<A-k>"] "abc\nabc\na|bc\n", "<C-v>k<A-k>d" => "a|c\na|c\na|c\n";

    alt_comma_keeps_one_cursor ["normal:<A-,>"] "|ab\ncd\n", "<A-j><A-,>x" => "ab\n|d\n";
    alt_comma_keeps_one_selection ["visual:<A-,>"] "|foo foo\n", "<C-n><C-n><A-,>d" => "foo| \n";
    alt_comma_keeps_the_line_selection ["visual-line:<A-,>"] "|a\nb\n", "V<A-,>" => "«a\n|»b\n";
    alt_comma_keeps_one_line_of_the_block ["visual-block:<A-,>"] "|ab\ncd\n", "<C-v>j<A-,>d" => "ab\n|d\n";

    every_operator_works_on_all_cursors ["normal:d", "operator:w"] "|ab cd\n|ab cd\n", "dw" => "|cd\n|cd\n";
    typing_goes_to_all_cursors ["insert:{text}", "insert:<BS>", "insert:<CR>"] "|a\n|b\n", "ixy<BS><CR><Esc>" => "x\n|a\nx\n|b\n";
    each_cursor_remembers_its_own_column ["normal:j"] "a|b\nabc|d\nabcdef\n", "j" => "ab\na|bcd\nabc|def\n";
    each_cursor_puts_its_own_text ["normal:p"] "|ab cd\n|ef gh\n", "yiw$p" => "ab cda|b\nef ghe|f\n";
}

pub mod syntax {
    //! `<A-o>` and `<A-i>` follow the syntax tree.
    crate::cases! {
        in "a.rs";
        alt_o_selects_the_surrounding_syntax ["normal:<A-o>", "visual:<A-o>"] "fn a() { b(1|2, 3); }\n", "<A-o><A-o>" => "fn a() { b«(12, 3)|»; }\n";
        alt_o_selects_the_token_first ["normal:<A-o>"] "fn a() { b(1|2, 3); }\n", "<A-o>" => "fn a() { b(«12|», 3); }\n";
        alt_i_selects_the_syntax_inside ["visual:<A-i>"] "fn a() { b(1|2, 3); }\n", "<A-o><A-o><A-i>" => "fn a() { b(«12|», 3); }\n";
        alt_i_does_nothing_without_a_selection ["normal:<A-i>"] "fn a() { b(1|2, 3); }\n", "<A-i>" => "fn a() { b(1|2, 3); }\n";
        alt_o_grows_a_line_selection ["visual-line:<A-o>"] "fn a() {\n    |b();\n}\n", "V<A-o>" => "fn a() «{\n    b();\n}|»\n";
        alt_i_shrinks_a_line_selection ["visual-line:<A-i>"] "|fn a() {}\n", "V<A-i>" => "«fn a() {}|»\n";
        alt_o_grows_a_block ["visual-block:<A-o>"] "fn a() { b(1|2, 3); }\n", "<C-v><A-o>" => "fn a() { b(«12|», 3); }\n";
        alt_i_shrinks_a_block ["visual-block:<A-i>"] "fn a() { |b(12); }\n", "<C-v>4l<A-i>" => "fn a() { «b|»(12); }\n";
    }
}

crate::scenarios! {
    ["normal:(", "normal:)"]
    fn parentheses_choose_the_primary_cursor() {
        let mut ed = Editor::new("|a\n|b\n|c\n");
        let mut lines = vec![ed.cursor().0];
        for key in [")", ")", ")", "(", "("] {
            ed.press(key);
            lines.push(ed.cursor().0);
        }
        assert_eq!(lines, [1, 2, 3, 1, 3, 2]);
        assert_eq!(ed.state(), "|a\n|b\n|c\n");
        ed.press("<A-,>");
        assert_eq!(ed.state(), "a\n|b\nc\n");
    }

    ["visual:(", "visual:)"]
    fn parentheses_choose_the_primary_selection() {
        let mut ed = Editor::new("|foo\nfoo\nfoo\n");
        ed.press("<C-n><C-n><C-n>");
        let mut lines = vec![ed.cursor().0];
        for key in [")", ")", "("] {
            ed.press(key);
            lines.push(ed.cursor().0);
        }
        assert_eq!(lines, [3, 1, 2, 1]);
        assert_eq!(ed.state(), "«foo|»\n«foo|»\n«foo|»\n");
        assert_eq!(ed.mode(), Mode::Visual);
    }

    ["visual-line:(", "visual-line:)"]
    fn parentheses_keep_a_line_selection() {
        let mut ed = Editor::new("|a\nb\nc\n");
        ed.press("Vj)(");
        assert_eq!(ed.state(), "«a\nb\n|»c\n");
        assert_eq!(ed.mode(), Mode::VisualLine);
    }

    ["visual-block:(", "visual-block:)"]
    fn parentheses_keep_a_block() {
        let mut ed = Editor::new("|ab\nab\nab\n");
        ed.press("<C-v>j)(l");
        assert_eq!(ed.state(), "«ab|»\n«ab|»\nab\n");
        assert_eq!(ed.mode(), Mode::VisualBlock);
    }

    ["normal:<A-j>", "normal:<Esc>"]
    fn the_status_line_counts_the_cursors() {
        let mut ed = Editor::new("|a\nb\nc\n");
        assert!(!ed.status_line().contains("cursors"));
        ed.press("<A-j><A-j>");
        assert!(ed.status_line().contains("3 cursors"), "{}", ed.status_line());
        ed.press("<Esc>");
        assert!(!ed.status_line().contains("cursors"), "Esc keeps one cursor");
    }
}
