//! Scrolling, windows, pickers, searches and the language server while something is selected.
//!
//! They do the same as in Normal mode, which other modules check, and the selection extends to
//! where the cursor goes.

use crate::harness::{covering, Editor, Setup};
use crate::visual::{selected, MODES};
use velix_vim::Mode;

/// (keys as in the catalog, keys pressed in Normal mode before selecting)
const SAME_AS_IN_NORMAL_MODE: &[(&str, &str)] = &[
    ("<C-d>", "20G"), ("<C-u>", "50G"), ("<C-f>", "20G"), ("<C-b>", "50G"),
    ("<PageDown>", "20G"), ("<PageUp>", "50G"),
    // Once with the cursor in the middle, and once at the edge, where it has to move.
    ("<C-e>", "50Gzz"), ("<C-y>", "50Gzz"), ("<C-e>", "50Gzt"), ("<C-y>", "50Gzb"),
    ("zz", "50G"), ("zt", "50G"), ("zb", "50G"),
    ("n", "gg/foo<CR>"), ("N", "20G/foo<CR>"), ("*", "10Gw"), ("#", "20Gw"),
    ("<C-w>v", "5G"), ("<C-w>s", "5G"),
    ("<C-w>h", "<C-w>v5G"), ("<C-w>l", "<C-w>v<C-w>h5G"),
    ("<C-w>k", "<C-w>s5G"), ("<C-w>j", "<C-w>s<C-w>k5G"), ("<C-w>w", "<C-w>v5G"),
    ("<Space>e", "5G"), ("<Space>E", "5G"), ("<Space>f", "5G"), ("<Space>b", "5G"),
    ("<Space>/", "5G"), ("<Space>s", "5G"), ("<Space>d", "5G"), ("<Space>?", "5G"),
    ("<Space>r", "5G"), ("<Space>a", "5G"),
];

/// Likewise, but the language server has to answer first.
const ANSWERED_BY_THE_SERVER: &[(&str, &str)] = &[
    ("K", "3Gw"), ("<Space>k", "3Gw"), ("gd", "3Gw"), ("gr", "3Gw"), ("]d", "3G"), ("[d", "3G"),
];

const CLOSES_THE_WINDOW: [&str; 2] = ["<C-w>q", "<C-w>c"];

pub fn claims() -> Vec<String> {
    MODES
        .iter()
        .flat_map(|(context, ..)| {
            SAME_AS_IN_NORMAL_MODE
                .iter()
                .chain(ANSWERED_BY_THE_SERVER)
                .map(|(keys, _)| *keys)
                .chain(CLOSES_THE_WINDOW)
                .chain(["<Paste>"])
                .map(move |keys| format!("{context}:{keys}"))
        })
        .collect()
}

fn long() -> Setup {
    // `foo` in every tenth line, after two spaces.
    let line = |n| if n % 10 == 0 { format!("  foo {n}\n") } else { format!("  line {n}\n") };
    Setup::new().open("a.txt", &(1..=100).map(line).collect::<String>())
}

/// The screen without colours and without the name of the mode, and the message.
fn outline(ed: &Editor) -> String {
    let mut rows = ed.screen_lines();
    rows.pop();
    let status_line = rows.pop().unwrap();
    rows.push(status_line[status_line.find("E:").unwrap_or(0)..].to_string());
    rows.push(ed.status().replace(ed.root.to_str().unwrap(), ""));
    rows.join("\n")
}

fn does_the_same(claim: String, keys: &str, before: &str, start: fn() -> Editor, wait: fn(&mut Editor)) {
    let (context, select, mode) = MODES
        .into_iter()
        .find(|(context, ..)| claim.starts_with(&format!("{context}:")))
        .unwrap();
    covering([&claim], || {
        let mut normal = start();
        normal.press(before);
        let from = normal.state();
        normal.press(keys);
        wait(&mut normal);
        let to = normal.state();

        let mut ed = start();
        ed.press(before);
        ed.press(select);
        ed.press(keys);
        wait(&mut ed);

        let what = format!("{before}{select}{keys} in {context}");
        assert!(outline(&ed) == outline(&normal), "{what}:\n{}\n{}", outline(&ed), outline(&normal));
        assert_eq!(ed.mode(), mode, "{what}");
        assert_eq!(ed.state(), selected(mode, &from, &to, false), "{what}");

        // Whatever popped up is closed first, and the selection is still there.
        let popped_up = ed.app.picker.is_some()
            || ed.app.help_popup
            || ed.app.hover_popup.is_some()
            || ed.app.explorer_focused;
        if popped_up {
            ed.press("<Esc>");
            normal.press("<Esc>");
            assert!(outline(&ed) == outline(&normal), "{what}<Esc>:\n{}", ed.screen());
            assert_eq!(ed.mode(), mode, "{what}<Esc>");
            assert_eq!(ed.state(), selected(mode, &from, &to, false), "{what}<Esc>");
        }
        ed.press("<Esc>");
        assert_eq!(ed.mode(), Mode::Normal);
    });
}

fn all_do_the_same(context: &str) {
    for (keys, before) in SAME_AS_IN_NORMAL_MODE {
        does_the_same(format!("{context}:{keys}"), keys, before, || long().start(), |_| {});
    }
    for (keys, before) in ANSWERED_BY_THE_SERVER {
        does_the_same(format!("{context}:{keys}"), keys, before, with_server, |ed| {
            ed.wait_for_lsp("answer", |ed| {
                ed.app.hover_popup.is_some()
                    || ed.app.picker.is_some()
                    || ed.status().contains("Definition")
                    || ed.status().contains("found")
            });
        });
    }
}

#[test]
fn common_commands_extend_a_selection() {
    all_do_the_same("visual");
}

#[test]
fn common_commands_extend_a_line_selection() {
    all_do_the_same("visual-line");
}

#[test]
fn common_commands_extend_a_block() {
    all_do_the_same("visual-block");
}

const CODE: &str = "// ERROR\nfn one() {}\n// one\n// one\n// WARN\n";

fn with_server() -> Editor {
    let mut ed = Setup::new().open("a.rs", CODE).lsp().start();
    ed.wait_for_lsp("diagnostics", |ed| ed.app.active_doc().diagnostics.len() == 2);
    ed.app.status_message.clear();
    ed
}

#[test]
fn closing_the_window_ends_the_selection() {
    for (context, select, _) in MODES {
        covering(CLOSES_THE_WINDOW.map(|keys| format!("{context}:{keys}")), || {
            for keys in CLOSES_THE_WINDOW {
                let mut ed = Setup::new().open("a.txt", "abc\nabc\n").start();
                ed.press("<C-w>v");
                ed.press(select);
                ed.press(keys);
                assert_eq!((ed.windows().len(), ed.mode()), (1, Mode::Normal), "{context}:{keys}");
                assert_eq!(ed.state(), "|abc\nabc\n");
            }
        });
    }
}

#[test]
fn a_paste_replaces_the_selection() {
    for (context, select, after) in [
        ("visual", "vl", "ax\ny|zd\nabcd\n"),
        ("visual-line", "V", "x\ny|z\nabcd\n"),
        ("visual-block", "<C-v>lj", "ax\ny|zd\nax\ny|zd\n"),
    ] {
        covering([format!("{context}:<Paste>")], || {
            let mut ed = Editor::new("a|bcd\nabcd\n");
            ed.press(select);
            ed.paste("x\ryz");
            assert_eq!((ed.state(), ed.mode()), (after.into(), Mode::Normal), "in {context}");
            assert_eq!(ed.clipboard.text(), None, "what was selected is not copied");
            ed.press("u");
            assert_eq!(ed.text(), "abcd\nabcd\n");
        });
    }
}

crate::scenarios! {
    ["visual:<C-w>w", "visual-line:<Space>f", "visual-block:<Space>b", "picker:<CR>"]
    fn going_to_another_file_ends_the_selection() {
        for select in ["v", "V", "<C-v>"] {
            for keys in ["<C-w>w", "<C-w>h", " fb.txt<CR>", " bb.txt<CR>", " e:e b.txt<CR>", " eGo", " eGp<Esc>"] {
                let mut ed = Setup::new().open("a.txt", "abc\nabc\n").open("b.txt", "b\n").start();
                // `b.txt` on the left, `a.txt` on the right.
                ed.press("<C-w>v<C-w>h:bn<CR><C-w>l");
                assert_eq!((ed.windows(), ed.file_name()), (vec!["b.txt".into(), "a.txt".into()], "a.txt".into()));
                ed.press(&format!("{select}l{keys}"));
                assert_eq!(ed.file_name(), "b.txt", "{select}l{keys}");
                assert_eq!(ed.mode(), Mode::Normal, "{select}l{keys}");
                assert_eq!(ed.state(), "|b\n");
                ed.press("x");
                assert_eq!(ed.text(), "\n");
            }
        }
    }

    ["visual:<Space>s", "picker:<CR>"]
    fn going_to_a_symbol_extends_the_selection() {
        let mut ed = Setup::new().open("a.rs", "fn a() {}\nfn b() {}\n").start();
        ed.press("v sb<CR>");
        assert_eq!(ed.state(), "«fn a() {}\nf|»n b() {}\n");
    }

    ["visual-line:$", "visual-line:j"]
    fn the_cursor_keeps_its_column_on_the_screen_in_visual_line_mode() {
        let mut ed = Editor::new("abc|def\nabcdef\n");
        ed.press("Vj");
        assert_eq!(ed.cursor(), (2, 4));
        ed.press("$");
        assert_eq!(ed.cursor(), (2, 7));
    }

    ["visual:l", "visual:j", "visual-line:l", "visual-line:j"]
    fn the_cursor_can_be_on_the_line_break() {
        for start in ["v", "V"] {
            let mut ed = Editor::new("ab|cd\nef\nghijk\n");
            ed.press(start);
            for (keys, cursor) in [("ll", (1, 5)), ("l", (1, 5)), ("j", (2, 3)), ("j", (3, 5)), ("k", (2, 3)), ("h", (2, 2))] {
                ed.press(keys);
                assert_eq!(ed.cursor(), cursor, "{start} {keys}");
            }
            ed.press("k<Esc>");
            assert_eq!(ed.cursor(), (1, 2));
        }
    }

    ["visual:G", "visual:zt"]
    fn an_empty_last_line_scrolls_like_in_normal_mode() {
        let text = format!("|{}\n", "x\n".repeat(100));
        let (mut normal, mut visual) = (Editor::new(&text), Editor::new(&text));
        visual.press("v");
        for keys in ["G", "zt"] {
            normal.press(keys);
            visual.press(keys);
            assert_eq!(visual.cursor(), (101, 1));
            assert_eq!(visual.app.panes[0].scroll_row, normal.app.panes[0].scroll_row, "{keys}");
        }
    }

    ["visual::"]
    fn substitute_edits_the_line_of_the_cursor() {
        let mut ed = Editor::new("|ab\n\n");
        ed.press("vj:s/a/x/<CR>");
        assert_eq!(ed.text(), "ab\n\n");
    }
}
