//! Typing in Insert and Replace mode.

use crate::harness::Editor;
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    typing_inserts_text ["insert:{text}"] "a|b", "i<lt>한 글>" => "a<한 글>|b";
    enter_breaks_the_line_and_keeps_the_indent ["insert:<CR>"] "  a|b\n", "i<CR>" => "  a\n  |b\n";
    enter_after_an_opening_bracket_indents_more ["insert:<CR>"] "  f(|\n", "A<CR>" => "  f(\n      |\n";
    tab_inserts_spaces ["insert:<Tab>"] "a|b", "i<Tab>" => "a    |b";
    backspace_deletes_before_the_cursor ["insert:<BS>"] "ab|c", "i<BS>" => "a|c";
    backspace_joins_lines ["insert:<BS>"] "a\n|b", "i<BS>" => "a|b";
    ctrl_h_deletes_before_the_cursor ["insert:<C-h>"] "ab|c", "i<C-h>" => "a|c";
    delete_removes_under_the_cursor ["insert:<Del>"] "a|bc", "i<Del>" => "a|c";
    ctrl_w_deletes_the_word_before ["insert:<C-w>"] "one two| x", "i<C-w>" => "one | x";
    left_moves_while_typing ["insert:<Left>"] "ab|c", "i<Left>x" => "ax|bc";
    right_moves_while_typing ["insert:<Right>"] "|ab", "i<Right><Right>x" => "abx|";
    up_moves_while_typing ["insert:<Up>"] "ab\nc|d\n", "i<Up>x" => "ax|b\ncd\n";
    down_moves_while_typing ["insert:<Down>"] "a|b\ncd\n", "i<Down>x" => "ab\ncx|d\n";
    escape_steps_back_onto_the_last_character ["insert:<Esc>"] "abc|", "ix<Esc>" => "abc|x";
    escape_stays_at_the_line_start ["insert:<Esc>"] "a\n|b", "i<Esc>" => "a\n|b";

    backspace_at_the_start_does_nothing ["insert:<BS>"] "|a\n", "i<BS>x<Esc>" => "|xa\n";
    delete_key_joins_lines ["insert:<Del>"] "a|b\nc\n", "a<Del>x<Esc>" => "ab|xc\n";
    ctrl_w_joins_lines ["insert:<C-w>"] "a\n|b\n", "i<C-w>x<Esc>" => "a|xb\n";
    ctrl_w_at_the_end_of_the_text_deletes_one_word ["insert:<C-w>"] "a |b", "A<C-w>" => "a |";
    ctrl_w_stops_at_the_line_start ["insert:<C-w>"] "a\n  |b\n", "i<C-w>x<Esc>" => "a\n|xb\n";
    ctrl_w_deletes_spaces_and_the_word_before ["insert:<C-w>"] "ab cd  |b\n", "i<C-w>x<Esc>" => "ab |xb\n";
}

crate::scenarios! {
    ["insert:<C-c>"]
    fn ctrl_c_leaves_insert_mode() {
        let mut ed = Editor::new("|ab");
        ed.press("ix<C-c>");
        assert_eq!(ed.mode(), Mode::Normal);
        assert_eq!(ed.state(), "|xab");
        ed.press("u");
        assert_eq!(ed.text(), "ab");
    }

    ["insert:<Paste>"]
    fn pasting_while_typing_is_literal() {
        let mut ed = Editor::new("  |a");
        ed.press("i");
        ed.paste("x {\r  y\r\n");
        assert_eq!(ed.state(), "  x {\n  y\n|a", "no indent is added");
        assert_eq!(ed.mode(), Mode::Insert);
    }

    ["replace:<Paste>"]
    fn pasting_in_replace_mode_overwrites() {
        let mut ed = Editor::new("|abcd");
        ed.press("R");
        ed.paste("xy");
        assert_eq!(ed.state(), "xy|cd");
        assert_eq!(ed.mode(), Mode::Replace);
    }
}
