//! What the language server provides. `mock_lsp.py` says how it answers.

use crate::harness::{Editor, Setup};
use velix_core::DiagnosticSeverity;
use velix_vim::Mode;

const MAIN: &str = "\
fn main() {
    helper(1);
    let 한글 = \"🎉\"; helper(2);
}

fn helper(n: i32) {}
";

fn start() -> Editor {
    ready(Setup::new().open("main.rs", MAIN))
}

fn ready(setup: Setup) -> Editor {
    let mut ed = setup.lsp().start();
    ed.wait_for_lsp("server", |ed| ed.status().contains("LSP ready"));
    ed
}

fn with_diagnostics() -> Editor {
    let mut ed = ready(Setup::new().open("a.rs", "// one\n// ERROR\n// three\n// 한글 WARN\n// five\n"));
    ed.wait_for_lsp("diagnostics", |ed| ed.app.active_doc().diagnostics.len() == 2);
    ed
}

fn hover(ed: &mut Editor) {
    ed.wait_for_lsp("hover", |ed| ed.app.hover_popup.is_some());
}

fn completion(ed: &mut Editor) {
    ed.wait_for_lsp("completion", |ed| ed.app.completion_popup.is_some());
}

/// Typing `ap` in the last line of a file with words to complete.
fn completing() -> Editor {
    let mut ed = ready(Setup::new().open("a.rs", "// apple apricot april banana\n\n"));
    ed.press("jiap<C-Space>");
    completion(&mut ed);
    ed
}

crate::scenarios! {
    ["normal:K", "normal:<Space>k", "hover:<Esc>"]
    fn hover_shows_the_documentation() {
        for keys in ["K", " k"] {
            let mut ed = start();
            ed.press("jw");
            ed.press(keys);
            hover(&mut ed);
            ed.assert_screen("docs for helper");
            ed.press("<Esc>");
            ed.assert_not_on_screen("docs for helper");
            assert_eq!(ed.cursor(), (2, 5));
        }
    }

    ["hover:{other}"]
    fn any_other_key_closes_the_hover_and_does_its_work() {
        let mut ed = start();
        ed.press("K");
        hover(&mut ed);
        ed.press("j");
        assert_eq!(ed.cursor(), (2, 1));
        ed.assert_not_on_screen("docs for");
        ed.press("wK");
        hover(&mut ed);
        ed.paste("x");
        ed.assert_not_on_screen("docs for");
    }

    ["normal:K", "outside:resize"]
    fn the_popups_fit_every_terminal() {
        let sizes = [(80, 24), (40, 11), (30, 9), (20, 6), (10, 4), (3, 3), (1, 1), (100, 30)];
        let mut ed = start();
        ed.press("K");
        hover(&mut ed);
        for (width, height) in sizes {
            ed.resize(width, height);
        }
        ed.assert_screen("docs for fn");
        let mut ed = completing();
        for (width, height) in sizes {
            ed.resize(width, height);
        }
        ed.assert_screen("apricot");
    }

    ["normal:gd"]
    fn gd_goes_to_the_definition() {
        let mut ed = start();
        ed.press("jwgd");
        ed.wait_for_lsp("definition", |ed| ed.status().contains("Definition"));
        assert_eq!(ed.cursor(), (6, 4));

        // The columns of the protocol count UTF-16 units.
        ed.press("jggjj$hhhgd");
        ed.wait_for_lsp("definition", |ed| ed.cursor() == (6, 4));
    }

    ["normal:gd"]
    fn gd_goes_to_other_files() {
        let mut ed = ready(
            Setup::new().open("a.rs", "// other\n").open("b.rs", "\n\nfn other() {}\n"),
        );
        ed.press("wgd");
        ed.wait_for_lsp("definition", |ed| ed.file_name() == "b.rs");
        assert_eq!(ed.cursor(), (3, 4));
        ed.press("gg0gd");
        ed.wait_for_lsp("answer", |ed| ed.status().contains("definition not found"));
    }

    ["normal:gd", "picker:<CR>"]
    fn gd_offers_a_choice_of_definitions() {
        let mut ed = ready(Setup::new().open("a.rs", "// two\nfn two() {}\nfn two() {}\n"));
        ed.press("wgd");
        ed.wait_for_lsp("definitions", |ed| ed.app.picker.is_some());
        ed.assert_screen("a.rs:2:4");
        ed.press("<Down><CR>");
        assert_eq!(ed.cursor().0, 3);
    }

    ["normal:gr", "picker:<CR>"]
    fn gr_lists_the_references() {
        let mut ed = start();
        ed.press("jwgr");
        ed.wait_for_lsp("references", |ed| ed.app.picker.is_some());
        for place in ["main.rs:2:5", "main.rs:3:20", "main.rs:6:4"] {
            ed.assert_screen(place);
        }
        ed.press("<Down><CR>");
        assert_eq!(ed.cursor().0, 3);
        ed.press("ggjj$gr");
        ed.wait_for_lsp("answer", |ed| ed.status().contains("no references"));
    }

    ["normal:]d", "normal:[d"]
    fn brackets_d_go_through_the_diagnostics() {
        let mut ed = with_diagnostics();
        for (keys, cursor, message) in [
            ("]d", (2, 4), "Ln 2: found ERROR"),
            ("]d", (4, 7), "Ln 4: found WARN"),
            ("]d", (2, 4), "found ERROR"),
            ("[d", (4, 7), "found WARN"),
            ("[d", (2, 4), "found ERROR"),
        ] {
            ed.press(keys);
            assert_eq!(ed.cursor(), cursor);
            ed.assert_status(message);
        }
        let mut ed = Editor::new("|a\nb\n");
        ed.press("]d[d");
        ed.assert_status("No diagnostics");
        assert_eq!(ed.state(), "|a\nb\n");
    }

    ["normal:<Space>d", "picker:<CR>"]
    fn space_d_lists_the_diagnostics() {
        let mut ed = with_diagnostics();
        ed.press(" d");
        ed.assert_screen("Diagnostics (<Space>d) (2/2)");
        ed.assert_screen("[E] Ln 2: found ERROR  (mock)");
        ed.assert_screen("[W] Ln 4: found WARN  (mock)");
        ed.press("WARN<CR>");
        assert_eq!(ed.cursor().0, 4);
    }

    ["set:nodiagnostics", "set:diagnostics", "insert:{text}"]
    fn diagnostics_follow_the_text() {
        let mut ed = with_diagnostics();
        assert!(ed.status_line().contains("E:1 W:1"), "{}", ed.status_line());
        let shown = |ed: &Editor| ed.screen_lines()[1].contains("found ERROR");
        assert!(shown(&ed));
        ed.press(":set nodiagnostics<CR>");
        assert!(!shown(&ed));
        ed.press(":set diagnostics<CR>");
        assert!(shown(&ed));

        ed.press("jccfixed<Esc>");
        ed.wait_for_lsp("diagnostics", |ed| ed.app.active_doc().diagnostics.len() == 1);
        assert_eq!(ed.app.active_doc().diagnostics[0].severity, DiagnosticSeverity::Warning);
        assert!(ed.status_line().contains("E:0 W:1"));
        ed.press("u");
        ed.wait_for_lsp("diagnostics", |ed| ed.app.active_doc().diagnostics.len() == 2);
    }

    ["normal:@{reg}"]
    fn the_server_hears_of_what_a_macro_changes() {
        let mut ed = ready(Setup::new().open("a.rs", "// one\n// two\n// three\n"));
        ed.press("qaA ERROR<Esc>jq2@a");
        assert_eq!(ed.text(), "// one ERROR\n// two ERROR\n// three ERROR\n");
        ed.wait_for_lsp("diagnostics", |ed| ed.app.active_doc().diagnostics.len() == 3);
    }

    ["insert:<C-Space>", "completion:<CR>"]
    fn completion_replaces_what_was_typed() {
        let mut ed = completing();
        ed.assert_screen("Completions");
        ed.assert_screen("apple  word");
        ed.assert_not_on_screen("banana  word");
        ed.press("<CR>");
        assert_eq!(ed.state(), "// apple apricot april banana\napple|\n");
        assert_eq!(ed.mode(), Mode::Insert);
        ed.press("!<Esc>");
        assert_eq!(ed.text(), "// apple apricot april banana\napple!\n");
        ed.press("o<Esc>.");
        ed.press("u");
        assert_eq!(ed.text(), "// apple apricot april banana\napple!\n\n");
    }

    ["completion:<Down>", "completion:<Tab>", "completion:<C-n>",
     "completion:<Up>", "completion:<S-Tab>", "completion:<C-p>"]
    fn choosing_a_completion() {
        for (next, previous) in [("<Down>", "<Up>"), ("<Tab>", "<S-Tab>"), ("<C-n>", "<C-p>")] {
            for (keys, word) in [
                (next.to_string(), "apricot"),
                (next.repeat(2), "april"),
                (next.repeat(3), "apple"),
                (previous.to_string(), "april"),
                (format!("{next}{previous}"), "apple"),
            ] {
                let mut ed = completing();
                ed.press(&keys);
                ed.press("<CR>");
                assert_eq!(ed.text().lines().nth(1), Some(word), "after {keys}");
            }
        }
    }

    ["completion:<Esc>", "insert:<Esc>"]
    fn escape_closes_only_the_completion() {
        let mut ed = completing();
        ed.press("<Esc>");
        ed.assert_not_on_screen("Completions");
        assert_eq!(ed.mode(), Mode::Insert);
        ed.press("<Esc>");
        assert_eq!(ed.mode(), Mode::Normal);
    }

    ["completion:{other}", "insert:<BS>", "insert:<Paste>"]
    fn typing_on_closes_the_completion() {
        for (key, line) in [("x", "apx"), ("<BS>", "a"), ("<Space>", "ap ")] {
            let mut ed = completing();
            ed.press(key);
            ed.assert_not_on_screen("Completions");
            assert_eq!(ed.text().lines().nth(1), Some(line));
        }
        let mut ed = completing();
        ed.paste("ple");
        ed.assert_not_on_screen("Completions");
        assert_eq!(ed.text().lines().nth(1), Some("apple"));
        ed.press(" zzz<C-Space>");
        ed.wait_for_lsp("answer", |ed| ed.status().contains("no completions"));
    }

    ["insert:<C-Space>", "completion:<CR>", "normal:."]
    fn a_completion_is_part_of_what_dot_repeats() {
        let mut ed = ready(Setup::new().open("a.rs", "// apple\n\n\n"));
        ed.press("jiap<C-Space>");
        completion(&mut ed);
        ed.press("<CR>;<Esc>j.");
        assert_eq!(ed.text(), "// apple\napple;\napple;\n");
    }

    ["normal:<Space>r", "normal:<Space>a"]
    fn what_is_not_supported_says_so() {
        let mut ed = Editor::new("|a\n");
        ed.press(" r");
        ed.assert_status("to rename");
        ed.press(" a");
        ed.assert_status("not supported yet");
        assert_eq!(ed.state(), "|a\n");
    }

    ["normal:K", "normal:gd", "normal:gr", "insert:<C-Space>"]
    fn without_a_server_the_reason_is_shown() {
        for keys in ["K", "gd", "gr", "i<C-Space>"] {
            let mut ed = Setup::new().open("a.rs", "fn a() {}\n").start();
            ed.press(keys);
            ed.assert_status("LSP unavailable for rust");
            assert_eq!(ed.text(), "fn a() {}\n");
        }
    }

    ["ex:lsp", "ex:w", "ex:e {arg}"]
    fn new_files_are_known_to_the_server_too() {
        let mut ed = start();
        ed.press(":lsp<CR>");
        ed.assert_status("LSP active for rust: python3");
        assert!(ed.status_line().contains("LSP:python3"));
        ed.press(":e new.rs<CR>ifn new() {}<Esc>:w<CR>0wK");
        hover(&mut ed);
        ed.assert_screen("docs for new");
    }
}
