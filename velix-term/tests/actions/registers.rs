//! Registers, the clipboard, marks and macros.

use crate::harness::Editor;
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    a_named_register_keeps_its_text ["normal:\"{reg}"] "|ab cd", "\"ayiwwyiw\"aP" => "ab a|bcd";
    an_uppercase_register_appends ["normal:\"{reg}"] "|ab cd", "\"ayiww\"Ayiw\"aP" => "ab abc|dcd";
    register_0_keeps_the_last_yank ["normal:\"{reg}"] "|ab cd", "yiwwdiw\"0p" => "ab a|b";
    the_black_hole_register_keeps_nothing ["normal:\"{reg}"] "|ab cd", "yiww\"_diwp" => "ab a|b";
    a_register_after_a_count ["normal:\"{reg}", "normal:{count}"] "|abcd", "2\"ax$\"ap" => "cda|b";

    m_sets_a_mark_that_moves_with_the_text ["normal:m{mark}", "normal:`{mark}"] "a|b\ncd\n", "maggOx<Esc>G`a" => "x\na|b\ncd\n";
    marks_are_separate ["normal:m{mark}", "normal:'{mark}"] "|a\nb\nc\n", "majmbj'a'b" => "a\n|b\nc\n";
    d_with_a_mark_deletes_to_it ["normal:m{mark}", "operator:'{mark}"] "|a\nb\nc\n", "majd'a" => "|c\n";

    q_records_and_at_plays ["normal:q{reg}", "normal:q (stop)", "normal:@{reg}"] "|a\nb\nc\n", "qaA;<Esc>jq@a" => "a;\nb;\n|c\n";
    at_at_plays_the_last_macro_again ["normal:@@"] "|a\nb\nc\nd\n", "qaA;<Esc>jq@a@@" => "a;\nb;\nc;\n|d\n";
    a_count_plays_a_macro_that_often ["normal:@{reg}", "normal:{count}"] "|1a\n1a\n1a\n1a\n1a\n", "qaxjq3@a" => "a\na\na\na\n|1a\n";
    a_macro_stops_where_a_motion_fails ["normal:@{reg}"] "|a\nb\nc\n", "qaA;<Esc>jq9@a" => "a;\nb;\nc|;\n";
    an_uppercase_macro_register_appends ["normal:q{reg}"] "|abcdef", "qaxqqAxq@a" => "|ef";
    one_undo_takes_back_a_macro ["normal:u"] "|abcdef", "qaxxq2@au" => "|cdef";
    dot_after_a_macro_repeats_its_last_change ["normal:."] "|abcdef", "qaxq@a." => "|def";
    a_yanked_line_can_be_played ["normal:@{reg}"] "|x\nabc\n", "\"ayiwj@a" => "x\n|bc\n";
}

pub mod visual {
    //! Macros and selections.
    crate::cases! {
        in "a.txt";
        a_macro_can_extend_the_selection ["visual:@{reg}", "normal:q{reg}"] "|abcd", "qalq0v@a" => "«ab|»cd";
        at_at_extends_the_selection ["visual:@@"] "|abcd", "qalq0v@a@@" => "«abc|»d";
        a_macro_can_extend_the_line_selection ["visual-line:@{reg}"] "|a\nb\nc\n", "qajqggV@a" => "«a\nb\n|»c\n";
        at_at_extends_the_line_selection ["visual-line:@@"] "|a\nb\nc\nd\n", "qajqggV@a@@" => "«a\nb\nc\n|»d\n";
        a_macro_can_extend_the_block ["visual-block:@{reg}"] "|ab\nab\n", "qajqgg<C-v>@a" => "«a|»b\n«a|»b\n";
        at_at_extends_the_block ["visual-block:@@"] "|a\na\na\na\n", "qajqgg<C-v>@a@@" => "«a|»\n«a|»\n«a|»\na\n";
        recording_can_start_and_stop_in_visual_mode ["visual:q{reg}", "visual:q (stop)"] "|abcdef", "vqalqd@a" => "c|def";
        recording_can_start_and_stop_in_visual_line_mode ["visual-line:q{reg}", "visual-line:q (stop)"] "|a\nb\nc\nd\ne\n", "Vqajqd@a" => "c\n|d\ne\n";
        recording_can_start_and_stop_in_visual_block_mode ["visual-block:q{reg}", "visual-block:q (stop)"] "|a\nb\nc\nd\ne\n", "<C-v>qajq<Esc><A-,>@a" => "a\nb\n|c\nd\ne\n";
    }
}

crate::scenarios! {
    ["normal:y", "normal:p"]
    fn yank_and_put_use_the_clipboard() {
        let mut ed = Editor::new("|ab cd\n");
        ed.press("yiw");
        assert_eq!(ed.clipboard.text().as_deref(), Some("ab"));
        ed.press("yy");
        assert_eq!(ed.clipboard.text().as_deref(), Some("ab cd\n"));
        ed.clipboard.copy_elsewhere("new");
        ed.press("P");
        assert_eq!(ed.state(), "ne|wab cd\n");
        ed.clipboard.copy_elsewhere("line\r\n");
        ed.press("p");
        assert_eq!(ed.state(), "newab cd\n|line\n");
    }

    ["normal:\"{reg}"]
    fn the_plus_and_star_registers_are_the_clipboard() {
        for reg in ["+", "*"] {
            let mut ed = Editor::new("|ab cd");
            ed.press(":set clipboard=<CR>yiw");
            assert_eq!(ed.clipboard.text(), None);
            ed.press(&format!("w\"{reg}yiw"));
            assert_eq!(ed.clipboard.text().as_deref(), Some("cd"));
            ed.clipboard.copy_elsewhere("X");
            ed.press(&format!("\"{reg}P"));
            assert_eq!(ed.state(), "ab |Xcd");
        }
    }

    ["normal:q{reg}", "normal:q (stop)"]
    fn the_status_line_shows_that_a_macro_is_recorded() {
        let mut ed = Editor::new("|abc");
        ed.press("qa");
        assert!(ed.status_line().contains("recording @a"));
        ed.press("q");
        assert!(!ed.status_line().contains("recording"));
    }

    ["normal:'{mark}", "normal:`{mark}"]
    fn a_missing_mark_moves_nothing() {
        for keys in ["'x", "`x"] {
            let mut ed = Editor::new("a|b\n");
            ed.press(keys);
            assert_eq!(ed.state(), "a|b\n");
        }
    }

    ["macro:<C-c>"]
    fn ctrl_c_interrupts_a_macro() {
        let mut ed = Editor::new("|0");
        ed.press("qaq");
        // Calls itself, so it would never end.
        ed.press("qaix<Esc>@aq");
        ed.press_quickly("@a");
        assert!(ed.app.macro_running());
        ed.press_quickly("<C-c>");
        assert!(!ed.app.macro_running());
        ed.assert_status("Macro interrupted");
        assert_eq!(ed.mode(), Mode::Normal);
        assert!(ed.text().len() > 10);
        ed.press("u");
        assert_eq!(ed.text(), "x0", "one undo takes the whole macro back");
    }

    ["macro:{typeahead}"]
    fn keys_typed_while_a_macro_runs_come_after_it() {
        let text = "a\n".repeat(20_000);
        let mut ed = Editor::new(&text);
        ed.press("qaA;<Esc>jq");
        ed.press_quickly("19000@a");
        assert!(ed.app.macro_running());
        ed.press_quickly("ggcwb<Esc>");
        ed.run_macro();
        assert_eq!(ed.text(), format!("b;\n{}{}", "a;\n".repeat(19_000), "a\n".repeat(999)));
    }

    ["normal:@{reg}"]
    fn a_macro_ends_where_it_opens_something() {
        for (key, on_screen) in [("f", "File Picker"), ("?", "Help"), ("E", "EXPLORER")] {
            let mut ed = Editor::new(&format!("|x {key}xx\n"));
            ed.press("\"ay$@a");
            ed.assert_screen(on_screen);
            assert_eq!(ed.text(), format!(" {key}xx\n"), "the rest is not played");
            ed.press("<Esc>");
            assert_eq!(ed.text(), format!(" {key}xx\n"));
        }
    }

    ["macro:<Paste>"]
    fn a_paste_is_refused_while_a_macro_runs() {
        let mut ed = Editor::new("|0");
        ed.press("qaqqaix<Esc>@aq");
        ed.press_quickly("@a");
        ed.paste("pasted");
        ed.assert_status("Paste ignored");
        ed.press_quickly("<C-c>");
        assert!(!ed.text().contains("pasted"));
    }
}
