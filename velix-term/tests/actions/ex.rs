//! Commands typed after `:`.

use crate::harness::{Editor, Setup};
use velix_vim::Mode;

/// `a.txt` and `b.txt`, both changed but not saved, with `a.txt` in the window.
fn two_changed() -> Editor {
    let mut ed = Setup::new().open("a.txt", "a\n").open("b.txt", "b\n").start();
    ed.press("ix<Esc>:bn<CR>iy<Esc>:bn<CR>");
    assert_eq!(ed.file_name(), "a.txt");
    ed
}

crate::cases! {
    in "a.txt";
    a_number_goes_to_the_line ["normal::", "command:<CR>", "ex:{line}"] "|a\nb\nc\nd\n", ":3<CR>" => "a\nb\n|c\nd\n";
    a_number_past_the_end_goes_to_the_last_line ["ex:{line}"] "|a\nb\n", ":99<CR>" => "a\n|b\n";
    backspace_corrects_the_command ["command:{text}", "command:<BS>"] "|a\nb\nc\n", ":4<BS>2<CR>" => "a\n|b\nc\n";
    a_command_ends_visual_mode ["visual::", "command:<Esc>"] "|abc\n", "vl:<Esc>x" => "a|c\n";
    a_command_ends_visual_line_mode ["visual-line::", "command:<Esc>"] "a|b\nc\n", "V:<Esc>x" => "|a\nc\n";
    a_command_ends_visual_block_mode ["visual-block::", "ex:{line}"] "|ab\nab\n", "<C-v>j:1<CR>x" => "|b\nab\n";
}

/// The text after `:s` commands, wherever the cursor goes.
const SUBSTITUTIONS: [(&str, &str, &str); 10] = [
    ("aa a\n|aa a\n", ":s/a/b/<CR>", "aa a\nba a\n"),
    ("aa a\n|aa a\n", ":s/a/b/g<CR>", "aa a\nbb b\n"),
    ("aa a\n|aa a\n", ":s/a/b<CR>", "aa a\nba a\n"),
    ("aa\n|c\naa\n", ":%s/a/b/<CR>", "ba\nc\nba\n"),
    ("aa\n|c\naa\n", ":%s/a/b/g<CR>", "bb\nc\nbb\n"),
    ("|k = v\n", ":%s/(\\w+) = (\\w+)/\\2 = \\1/<CR>", "v = k\n"),
    ("|ab\n", ":s/ab/[&]/<CR>", "[ab]\n"),
    ("|a/b\n", ":s/a\\/b/c\\/d/<CR>", "c/d\n"),
    ("|a,b\n", ":s/,/\\n/<CR>", "a\nb\n"),
    ("|a b\n", ":s/a //<CR>", "b\n"),
];

crate::scenarios! {
    ["ex:s/", "ex:%s/"]
    fn s_replaces_in_the_line_and_percent_s_everywhere() {
        for (before, keys, after) in SUBSTITUTIONS {
            let mut ed = Editor::new(before);
            ed.press(keys);
            assert_eq!(ed.text(), after, "after {keys}");
            ed.press("u");
            assert_eq!(ed.text(), before.replace('|', ""), "one undo takes {keys} back");
        }
    }

    ["ex:s/", "ex:%s/"]
    fn s_reports_what_it_did() {
        let mut ed = Editor::new("|aa\na\n");
        ed.press(":%s/a/b/g<CR>");
        ed.assert_status("3 substitution(s)");
        ed.press(":s/zzz/b/<CR>");
        ed.assert_status("Pattern not found: zzz");
        ed.press(":%s/(/b/<CR>");
        ed.assert_status("Invalid regex");
        assert_eq!(ed.text(), "bb\nb\n");
    }

    ["ex:w", "ex:write", "ex:w!", "ex:write!"]
    fn w_writes_the_file() {
        for command in ["w", "write", "w!", "write!"] {
            let mut ed = Editor::new("|abc\n");
            ed.press("x");
            assert!(ed.status_line().contains("a.txt [+]"));
            ed.press(&format!(":{command}<CR>"));
            assert_eq!(ed.read("a.txt"), "bc\n", ":{command}");
            ed.assert_status("Written");
            assert!(!ed.status_line().contains("[+]"));
        }
    }

    ["ex:w {arg}", "ex:w! {arg}"]
    fn w_with_a_name_writes_there() {
        let mut ed = Setup::new().open("a.txt", "abc\n").file("b.txt", "old\n").start();
        ed.press("x:w new.txt<CR>");
        assert_eq!(ed.read("new.txt"), "bc\n");
        assert_eq!(ed.read("a.txt"), "abc\n");
        assert_eq!(ed.file_name(), "new.txt");

        ed.press(":w b.txt<CR>");
        ed.assert_status("exists (use :w! to overwrite)");
        assert_eq!(ed.read("b.txt"), "old\n");
        ed.press(":w! b.txt<CR>");
        assert_eq!(ed.read("b.txt"), "bc\n");
    }

    ["ex:w"]
    fn w_without_any_name_is_refused() {
        let mut ed = Setup::new().start();
        ed.press("ihello<Esc>:w<CR>");
        ed.assert_status("No file name");
        ed.press(":w hello.txt<CR>");
        assert_eq!(ed.read("hello.txt").trim_end(), "hello");
    }

    ["ex:wa", "ex:wall", "ex:wa!", "ex:wall!"]
    fn wa_writes_all_files() {
        for command in ["wa", "wall", "wa!", "wall!"] {
            let mut ed = two_changed();
            ed.press(&format!(":{command}<CR>"));
            assert_eq!((ed.read("a.txt"), ed.read("b.txt")), ("xa\n".into(), "yb\n".into()));
            ed.assert_status("Written 2 buffers");
            assert!(!ed.app.should_quit);
        }
    }

    ["ex:q", "ex:quit"]
    fn q_quits_unless_something_is_unsaved() {
        for command in ["q", "quit"] {
            let mut ed = Editor::new("|abc\n");
            ed.press(&format!("x:{command}<CR>"));
            assert!(!ed.app.should_quit);
            ed.assert_status("Unsaved changes");
            ed.press(&format!("u:{command}<CR>"));
            assert!(ed.app.should_quit);
        }
    }

    ["ex:q!", "ex:quit!"]
    fn q_with_a_bang_discards_changes() {
        for command in ["q!", "quit!"] {
            let mut ed = Editor::new("|abc\n");
            ed.press(&format!("x:{command}<CR>"));
            assert!(ed.app.should_quit);
            assert_eq!(ed.read("a.txt"), "abc\n");
        }
    }

    ["ex:q", "ex:q!", "ex:wq"]
    fn quitting_closes_only_the_window_if_there_are_more() {
        for command in ["q", "q!", "wq"] {
            let mut ed = two_changed();
            ed.press(&format!("<C-w>v:bn<CR>:{command}<CR>"));
            assert!(!ed.app.should_quit);
            assert_eq!(ed.windows(), ["a.txt"]);
        }
    }

    ["ex:qa", "ex:qall"]
    fn qa_quits_unless_something_is_unsaved() {
        for command in ["qa", "qall"] {
            let mut ed = two_changed();
            ed.press(&format!(":{command}<CR>"));
            assert!(!ed.app.should_quit);
            ed.assert_status("Unsaved changes");
            ed.press(&format!(":wa<CR><C-w>v:{command}<CR>"));
            assert!(ed.app.should_quit);
        }
    }

    ["ex:qa!", "ex:qall!"]
    fn qa_with_a_bang_discards_all_changes() {
        for command in ["qa!", "qall!"] {
            let mut ed = two_changed();
            ed.press(&format!("<C-w>v:{command}<CR>"));
            assert!(ed.app.should_quit);
            assert_eq!((ed.read("a.txt"), ed.read("b.txt")), ("a\n".into(), "b\n".into()));
        }
    }

    ["ex:wq", "ex:x", "ex:xit", "ex:wq!", "ex:x!", "ex:xit!"]
    fn wq_writes_and_quits() {
        for command in ["wq", "x", "xit", "wq!", "x!", "xit!"] {
            let mut ed = Editor::new("|abc\n");
            ed.press(&format!("x:{command}<CR>"));
            assert_eq!(ed.read("a.txt"), "bc\n");
            assert!(ed.app.should_quit, ":{command}");
        }
    }

    ["ex:wq"]
    fn wq_does_not_lose_changes_to_other_files() {
        let mut ed = two_changed();
        ed.press(":wq<CR>");
        assert!(!ed.app.should_quit);
        ed.assert_status("b.txt has unsaved changes");
        assert_eq!(ed.read("a.txt"), "xa\n");
    }

    ["ex:wq {arg}"]
    fn wq_with_a_name_writes_there_and_quits() {
        let mut ed = Editor::new("|abc\n");
        ed.press("x:wq new.txt<CR>");
        assert_eq!((ed.read("a.txt"), ed.read("new.txt")), ("abc\n".into(), "bc\n".into()));
        assert!(ed.app.should_quit);
    }

    ["ex:wqa", "ex:wqall", "ex:xa", "ex:xall", "ex:wqa!", "ex:wqall!", "ex:xa!", "ex:xall!"]
    fn wqa_writes_all_files_and_quits() {
        for command in ["wqa", "wqall", "xa", "xall", "wqa!", "wqall!", "xa!", "xall!"] {
            let mut ed = two_changed();
            ed.press(&format!(":{command}<CR>"));
            assert_eq!((ed.read("a.txt"), ed.read("b.txt")), ("xa\n".into(), "yb\n".into()));
            assert!(ed.app.should_quit, ":{command}");
        }
    }

    ["ex:w", "ex:wa"]
    fn a_new_file_appears_in_the_explorer() {
        for command in ["w", "wa"] {
            let mut ed = Setup::new().open("a.txt", "a\n").start();
            ed.press("<Space>e<Esc>:e new.txt<CR>ihello<Esc>");
            ed.assert_not_on_screen("• new.txt");
            ed.press(&format!(":{command}<CR>"));
            ed.assert_screen("• new.txt");
        }
    }

    ["ex:wa", "ex:wqa", "ex:wqa!"]
    fn what_cannot_be_written_is_not_lost() {
        let mut ed = two_changed();
        ed.write_elsewhere("a.txt", "theirs\n");
        for command in ["wa", "wqa"] {
            ed.press(&format!(":{command}<CR>"));
            assert!(!ed.app.should_quit, ":{command}");
            assert_eq!((ed.read("a.txt"), ed.read("b.txt")), ("theirs\n".into(), "yb\n".into()));
            ed.assert_status("a.txt");
        }
        ed.press(":wqa!<CR>");
        assert_eq!(ed.read("a.txt"), "xa\n");
        assert!(ed.app.should_quit);

        let mut ed = Setup::new().start();
        ed.press("ihello<Esc>:wqa<CR>");
        ed.assert_status("No file name");
        assert!(!ed.app.should_quit);
        assert_eq!(ed.text().trim_end(), "hello");
    }

    ["ex:e {arg}", "ex:edit {arg}"]
    fn e_opens_a_file() {
        for command in ["e", "edit"] {
            let mut ed = Setup::new().open("a.txt", "a\n").file("dir/b.txt", "b\n").start();
            ed.press(&format!(":{command} dir/b.txt<CR>"));
            assert_eq!((ed.file_name(), ed.text()), ("b.txt".into(), "b\n".into()));
            ed.press(&format!(":{command} new.txt<CR>"));
            assert_eq!((ed.file_name(), ed.text()), ("new.txt".into(), "".into()));
            assert!(!ed.exists("new.txt"), "a new file is only written on :w");
            ed.press("ix<Esc>:w<CR>");
            assert!(ed.exists("new.txt"));
        }
    }

    ["ex:e {arg}"]
    fn e_with_the_open_file_does_not_scroll() {
        let lines: String = (1..=100).map(|n| format!("line {n}\n")).collect();
        let mut ed = Setup::new().open("a.txt", &lines).file("b.txt", &lines).start();
        ed.press("50Gzz");
        let shown = ed.screen_lines()[..10].to_vec();
        ed.press(":e a.txt<CR>");
        assert_eq!(ed.screen_lines()[..10], shown);
        ed.press(":e b.txt<CR>");
        assert!(ed.screen_lines()[0].trim_end().ends_with("line 1"), "{}", ed.screen());
    }

    ["ex:e {arg}"]
    fn e_with_a_directory_opens_the_explorer() {
        let mut ed = Setup::new().open("a.txt", "a\n").file("dir/b.txt", "b\n").start();
        ed.press(":e dir<CR>");
        assert!(ed.app.explorer_focused);
        ed.assert_screen("dir/");
        ed.assert_screen("b.txt");
    }

    ["ex:e", "ex:edit", "ex:e!", "ex:edit!"]
    fn e_without_a_name_loads_the_file_again() {
        for command in ["e", "edit"] {
            let mut ed = Editor::new("|abc\n");
            ed.write_elsewhere("a.txt", "new\n");
            ed.press(&format!(":{command}<CR>"));
            assert_eq!(ed.text(), "new\n");

            ed.press(&format!("x:{command}<CR>"));
            ed.assert_status("unsaved changes");
            assert_eq!(ed.text(), "ew\n");
            ed.press(&format!(":{command}!<CR>"));
            assert_eq!(ed.text(), "new\n");
        }
    }

    ["ex:bn", "ex:bnext", "ex:bp", "ex:bprev", "ex:bprevious"]
    fn bn_and_bp_go_through_the_buffers() {
        let mut ed = Setup::new().open("a", "").open("b", "").open("c", "").start();
        let steps = [
            ("bn", "b"), ("bnext", "c"), ("bn", "a"),
            ("bp", "c"), ("bprev", "b"), ("bprevious", "a"),
        ];
        for (command, name) in steps {
            ed.press(&format!(":{command}<CR>"));
            assert_eq!(ed.file_name(), name, "after :{command}");
        }
    }

    ["ex:bd", "ex:bdelete", "ex:bd!", "ex:bdelete!"]
    fn bd_closes_the_buffer() {
        for command in ["bd", "bdelete"] {
            let mut ed = Setup::new().open("a.txt", "a\n").open("b.txt", "b\n").start();
            ed.press(&format!("x:{command}<CR>"));
            ed.assert_status("unsaved changes");
            assert_eq!(ed.file_name(), "a.txt");
            ed.press(&format!(":{command}!<CR>"));
            assert_eq!(ed.file_name(), "b.txt");
            ed.press(&format!(":{command}<CR>"));
            ed.assert_status("last buffer");
            assert_eq!(ed.file_name(), "b.txt");
            assert_eq!(ed.read("a.txt"), "a\n");
        }
    }

    ["ex:ls", "ex:buffers"]
    fn ls_lists_the_buffers() {
        for command in ["ls", "buffers"] {
            let mut ed = Setup::new().open("a.txt", "").open("b.txt", "").start();
            ed.press(&format!(":{command}<CR>"));
            ed.assert_screen("Buffers (<Space>b) (2/2)");
            ed.press("<Down><CR>");
            assert_eq!(ed.file_name(), "b.txt");
        }
    }

    ["ex:Ex", "ex:Explore", "ex:E", "ex:explorer", "ex:Ex {arg}"]
    fn ex_opens_the_explorer() {
        for command in ["Ex", "Explore", "E", "explorer"] {
            let mut ed = Setup::new().open("a.txt", "").file("dir/b.txt", "").start();
            ed.press(&format!(":{command}<CR>"));
            assert!(ed.app.explorer_focused);
            ed.assert_screen("▸ dir/");
            ed.press("q:Ex dir<CR>");
            assert!(ed.app.explorer_focused);
            ed.assert_screen("b.txt");
            ed.assert_not_on_screen("▸ dir/");
            ed.press("q:Ex nowhere<CR>");
            ed.assert_status("Directory not found: nowhere");
        }
    }

    ["ex:h", "ex:help"]
    fn h_shows_the_help() {
        for command in ["h", "help"] {
            let mut ed = Editor::new("a\n");
            ed.press(&format!(":{command}<CR>"));
            ed.assert_screen("Velix Help");
        }
    }

    ["ex:lsp", "ex:lsp-info", "ex:LspInfo"]
    fn lsp_tells_about_the_language_server() {
        for command in ["lsp", "lsp-info", "LspInfo"] {
            let mut ed = Setup::new().open("a.rs", "").start();
            ed.press(&format!(":{command}<CR>"));
            ed.assert_status("LSP unavailable for rust");
        }
    }

    ["command:<CR>"]
    fn an_unknown_command_is_reported() {
        let mut ed = Editor::new("|a\n");
        ed.press(":frobnicate<CR>");
        ed.assert_status("Unknown command: :frobnicate");
        ed.press(":<CR>");
        assert_eq!((ed.mode(), ed.state()), (Mode::Normal, "|a\n".into()));
    }
}
