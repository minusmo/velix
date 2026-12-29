//! Searching, and the prompts on the bottom line.

use crate::harness::Editor;
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    slash_finds_the_next_match ["normal:/", "search:{text}", "search:<CR>"] "|foo bar\nbar\n", "/bar<CR>" => "foo |bar\nbar\n";
    slash_wraps_around ["normal:/"] "foo\nb|ar\n", "/foo<CR>" => "|foo\nbar\n";
    slash_takes_a_regex ["normal:/"] "|ab a1 a22\n", "/a[0-9]+<CR>n" => "ab a1 |a22\n";
    question_mark_finds_the_previous_match ["normal:?", "search:<CR>"] "foo\nfoo\n|bar\n", "?foo<CR>" => "foo\n|foo\nbar\n";
    question_mark_wraps_around ["normal:?"] "|foo\nbar\nfoo\n", "?foo<CR>" => "foo\nbar\n|foo\n";
    n_goes_to_the_next_match ["normal:n"] "|a\nx1\nx2\nx3\n", "/x<CR>nn" => "a\nx1\nx2\n|x3\n";
    big_n_goes_back ["normal:N"] "|a\nx1\nx2\nx3\n", "/x<CR>nnN" => "a\nx1\n|x2\nx3\n";
    n_keeps_the_direction_of_the_search ["normal:?", "normal:n", "normal:N"] "x1\nx2\nx3\n|a\n", "?x<CR>nnN" => "x1\n|x2\nx3\na\n";
    star_finds_the_word_under_the_cursor ["normal:*"] "f|oo food foo\n", "*" => "foo food |foo\n";
    star_wraps_around ["normal:*"] "foo bar f|oo\n", "*" => "|foo bar foo\n";
    star_finds_no_word_on_an_empty_line ["normal:*"] "ab\n|\nab\n", "*" => "ab\n|\nab\n";
    hash_finds_the_word_backward ["normal:#"] "foo food f|oo\n", "#" => "|foo food foo\n";
    n_repeats_star_and_hash ["normal:*", "normal:#", "normal:n"] "|foo foo foo foo\n", "*n#n" => "|foo foo foo foo\n";
    backspace_corrects_the_pattern ["search:<BS>"] "|a\nbar\nbaz\n", "/baz<BS>r<CR>" => "a\n|bar\nbaz\n";
    escape_gives_up_the_search ["search:<Esc>"] "|a\nbar\n", "/bar<Esc>x" => "|\nbar\n";

    slash_extends_the_selection ["visual:/"] "|ab cd ef\n", "v/ef<CR>" => "«ab cd e|»f\n";
    slash_extends_the_line_selection ["visual-line:/"] "|a\nb\nc\nd\n", "V/c<CR>" => "«a\nb\nc\n|»d\n";
    slash_extends_the_block ["visual-block:/"] "|abc\nabX\nabc\n", "<C-v>/X<CR>" => "«abc|»\n«abX|»\nabc\n";
    question_mark_extends_the_selection ["visual:?"] "ab cd e|f\n", "v?cd<CR>" => "ab «|cd ef»\n";
    question_mark_extends_the_line_selection ["visual-line:?"] "a\nb\nc\n|d\n", "V?b<CR>" => "a\n«|b\nc\nd\n»";
    question_mark_extends_the_block ["visual-block:?"] "aX\na|b\n", "<C-v>?a<CR>?a<CR>" => "«|aX»\n«|ab»\n";
    escape_returns_to_the_selection ["search:<Esc>"] "|ab cd\n", "vl/cd<Esc>d" => "| cd\n";

    s_selects_matches_in_the_selection ["visual:s", "regex:{text}", "regex:<CR>"] "|foo bar foo\nfoo\n", "vj0hsfoo<CR>" => "«foo|» bar «foo|»\nfoo\n";
    s_selects_matches_in_the_lines ["visual-line:s"] "|a1 b2\nc3\nd4\n", "Vjs[0-9]<CR>" => "a«1|» b«2|»\nc«3|»\nd4\n";
    s_selects_matches_in_the_block ["visual-block:s"] "|a1 2\nb3 4\n", "<C-v>jls[0-9]<CR>" => "a«1|» 2\nb«3|» 4\n";
    s_edits_every_match ["visual:s"] "|a, b, c\n", "v$s[a-z]<CR>cx<Esc>" => "|x, |x, |x\n";
    big_s_splits_the_selection ["visual:S"] "|a, bc, d\n", "v$S, <CR>" => "«a|», «bc|», «d|»\n";
    big_s_splits_the_lines ["visual-line:S"] "|a, b\nc\n", "VS, <CR>" => "«a|», «b\n|»c\n";
    big_s_splits_the_block ["visual-block:S"] "|a-b\nc-d\n", "<C-v>j$S-<CR>" => "«a|»-«b|»\n«c|»-«d|»\n";
    backspace_corrects_the_regex ["regex:<BS>"] "|ab\n", "Vsbx<BS><CR>" => "a«b|»\n";
    escape_gives_up_selecting_matches ["regex:<Esc>"] "|ab c\n", "vlsb<Esc>d" => "| c\n";
    escape_returns_to_the_line_selection ["regex:<Esc>"] "|ab\nc\n", "Vsb<Esc>d" => "|c\n";
    j_starts_from_the_column_of_a_match ["normal:j"] "abc|d\nx\nyzab\nabcdef\n", "j/z<CR>j" => "abcd\nx\nyzab\na|bcdef\n";
}

/// Keys that open a prompt, what the bottom line then shows, and the mode after `<Esc>`.
const PROMPTS: [(&str, &str, Mode); 5] = [
    (":", ":", Mode::Normal),
    ("/", "/", Mode::Normal),
    ("?", "?", Mode::Normal),
    ("Vs", "select regex: ", Mode::VisualLine),
    ("VS", "split regex: ", Mode::VisualLine),
];

crate::scenarios! {
    [
        "command:{text}", "command:<BS>", "command:<Esc>",
        "search:{text}", "search:<BS>", "search:<Esc>",
        "regex:{text}", "regex:<BS>", "regex:<Esc>",
    ]
    fn every_prompt_can_be_edited_and_closed() {
        for (open, label, mode_after) in PROMPTS {
            let mut ed = Editor::new("|ab cd\n");
            ed.press(open);
            ed.press("xy z<BS>");
            assert!(ed.command_line().starts_with(&format!("{label}xy █")), "{}", ed.command_line());
            ed.press("<Esc>");
            assert_eq!(ed.mode(), mode_after, "after {open}<Esc>");
            assert!(!ed.command_line().contains("xy"));

            // Deleting past the start closes the prompt too.
            ed.press("<Esc>");
            ed.press(open);
            ed.press("a<BS>");
            assert_ne!(ed.mode(), mode_after);
            ed.press("<BS>");
            assert_eq!(ed.mode(), mode_after, "after {open}<BS>");
            assert_eq!(ed.text(), "ab cd\n");
        }
    }

    ["command:<Paste>", "search:<Paste>", "regex:<Paste>"]
    fn the_first_line_of_a_paste_goes_into_the_prompt() {
        for (open, label, _) in PROMPTS {
            let mut ed = Editor::new("|ab cd\n");
            ed.press(open);
            ed.paste("one two\nthree");
            assert!(
                ed.command_line().starts_with(&format!("{label}one two█")),
                "{}", ed.command_line()
            );
        }
    }

    ["search:<CR>", "normal:*"]
    fn what_is_not_there_is_reported() {
        let mut ed = Editor::new("a|b\n  \n");
        ed.press("/nothing<CR>");
        ed.assert_status("Pattern not found: nothing");
        ed.press("/(<CR>");
        ed.assert_status("Invalid regex");
        assert_eq!(ed.state(), "a|b\n  \n");
        ed.press("j*");
        assert_eq!(ed.state(), "ab\n | \n");
    }

    ["regex:<CR>"]
    fn a_regex_without_matches_keeps_the_selection() {
        let mut ed = Editor::new("|ab\ncd\n");
        ed.press("Vsx<CR>");
        ed.assert_status("No matches");
        assert_eq!((ed.state(), ed.mode()), ("«ab\n|»cd\n".into(), Mode::VisualLine));
        ed.press("s(<CR>");
        ed.assert_status("Invalid regex");
        assert_eq!((ed.state(), ed.mode()), ("«ab\n|»cd\n".into(), Mode::VisualLine));
    }

    ["search:<CR>", "normal:<Esc>"]
    fn matches_are_highlighted_until_escape() {
        let mut ed = Editor::new("|a foo\nb foo\n");
        // Background of the word on the second line, which has no cursor.
        let background = |ed: &Editor| {
            let row = &ed.screen_lines()[1];
            let column = row[..row.find("foo").unwrap()].chars().count();
            ed.buffer()[(column as u16, 1)].bg
        };
        let plain = background(&ed);
        ed.press("/foo<CR>");
        assert_ne!(background(&ed), plain);
        ed.press("<Esc>");
        assert_eq!(background(&ed), plain);
    }
}
