//! The pickers behind `<Space>`, the help, and the hints for unfinished commands.

use std::collections::BTreeSet;

use crate::catalog;
use crate::harness::{Editor, Setup};

fn start() -> Editor {
    Setup::new()
        .open("main.rs", "struct Point;\n\nfn alpha() {}\n\nfn beta() {}\n")
        .file("docs/notes.txt", "first\nneedle here\n")
        .file("other.txt", "one\ntwo needle\n")
        .file(".git/config", "needle\n")
        .start()
}

/// The entries in the list of the picker and which one is selected.
fn entries(ed: &Editor) -> (Vec<String>, usize) {
    let picker = ed.app.picker.as_ref().expect("a picker is open");
    let labels: Vec<String> = picker
        .filtered_indices
        .iter()
        .map(|&i| picker.all_items[i].label.clone())
        .collect();
    for label in &labels {
        ed.assert_screen(label);
    }
    (labels, picker.selected)
}

crate::scenarios! {
    ["normal:<Space>f", "picker:{text}", "picker:<BS>", "picker:<CR>"]
    fn finding_a_file() {
        let mut ed = start();
        ed.press(" f");
        ed.assert_screen("File Picker (<Space>f) (3/3)");
        assert_eq!(entries(&ed).0, ["docs/notes.txt", "main.rs", "other.txt"]);
        ed.assert_screen("first");
        ed.press("qq");
        assert_eq!(entries(&ed).0.len(), 0);
        ed.press("<BS><BS>otr");
        assert_eq!(entries(&ed).0, ["other.txt"], "letters may be missing");
        ed.assert_screen("two needle");
        ed.press("<CR>");
        assert_eq!(ed.file_name(), "other.txt");
        ed.assert_not_on_screen("File Picker");
    }

    ["picker:<Down>", "picker:<Tab>", "picker:<C-n>", "picker:<C-j>",
     "picker:<Up>", "picker:<S-Tab>", "picker:<C-p>", "picker:<C-k>"]
    fn choosing_an_entry() {
        let pairs = [("<Down>", "<Up>"), ("<Tab>", "<S-Tab>"), ("<C-n>", "<C-p>"), ("<C-j>", "<C-k>")];
        for (next, previous) in pairs {
            let mut ed = start();
            ed.press(" f");
            for (key, selected) in [
                (next, 1), (next, 2), (next, 0), (previous, 2), (previous, 1),
            ] {
                ed.press(key);
                assert_eq!(entries(&ed).1, selected, "after {key}");
            }
            ed.press("<CR>");
            assert_eq!(ed.file_name(), "main.rs");
        }
    }

    ["picker:<Esc>"]
    fn escape_closes_the_picker() {
        for keys in [" f", " b", " /", " s", " d"] {
            let mut ed = start();
            let before = ed.snapshot();
            ed.press(keys);
            assert!(ed.snapshot() != before);
            ed.press("x<Esc>");
            assert!(ed.snapshot() == before, "after {keys}x<Esc>");
        }
    }

    ["picker:<Paste>"]
    fn pasting_a_query() {
        let mut ed = start();
        ed.press(" /");
        ed.paste("two needle\nignored");
        assert_eq!(entries(&ed).0, ["other.txt:2: two needle"]);
    }

    ["picker:<CR>"]
    fn enter_without_any_match_only_closes_the_picker() {
        let mut ed = start();
        ed.press(" fzzz<CR>");
        ed.assert_not_on_screen("File Picker");
        assert_eq!(ed.file_name(), "main.rs");
    }

    ["normal:<Space>/"]
    fn searching_in_all_files() {
        let mut ed = start();
        ed.press(" /NEED");
        ed.assert_screen("Global Grep");
        let mut found = entries(&ed).0;
        found.sort();
        assert_eq!(found, ["docs/notes.txt:2: needle here", "other.txt:2: two needle"]);
        ed.press("le here<CR>");
        assert_eq!((ed.file_name(), ed.cursor().0), ("notes.txt".into(), 2));
    }

    ["normal:<Space>b"]
    fn switching_the_buffer() {
        let mut ed = start();
        ed.press(":e other.txt<CR>x b");
        ed.assert_screen("Buffers (<Space>b) (2/2)");
        assert_eq!(entries(&ed).0, ["main.rs", "other.txt [+]"]);
        ed.press("main<CR>");
        assert_eq!(ed.file_name(), "main.rs");
    }

    ["normal:<Space>s"]
    fn going_to_a_symbol() {
        let mut ed = start();
        ed.press(" s");
        ed.assert_screen("Document Symbols");
        assert_eq!(entries(&ed).0.len(), 3);
        ed.press("beta<CR>");
        assert_eq!(ed.cursor().0, 5);
    }

    ["normal:<Space>?", "help:<Esc>", "help:q", "help:<CR>"]
    fn the_help_stays_until_it_is_closed() {
        for key in ["<Esc>", "q", "<CR>"] {
            let mut ed = start();
            let before = ed.snapshot();
            ed.press(" ?");
            ed.assert_screen("Velix Help");
            ed.press("xj");
            ed.assert_screen("Velix Help");
            ed.press(key);
            assert!(ed.snapshot() == before, "after {key}");
        }
    }

    ["normal:<Space>f", "operator:<Esc>"]
    fn every_hint_is_a_real_command() {
        let known: BTreeSet<String> =
            catalog::all().into_iter().map(|(context, keys)| format!("{context}:{keys}")).collect();
        for (context, prefix) in [
            ("normal", " "), ("normal", "g"), ("normal", "["), ("normal", "]"),
            ("normal", "<C-w>"), ("normal", "z"), ("operator", "di"), ("operator", "da"),
            ("operator", "d"), ("operator", "c"), ("operator", "y"),
        ] {
            let mut ed = start();
            ed.press(prefix);
            let (title, hints) = ed.app.vim.which_key_hints().expect(prefix);
            ed.assert_screen(title);
            match prefix {
                "di" => assert!(title.starts_with("Inside")),
                "da" => assert!(title.starts_with("Around")),
                _ => {}
            }
            for (keys, what) in hints {
                ed.assert_screen(what);
                let separators = if keys.contains(',') { [',', ' '] } else { ['/', ' '] };
                let names: Vec<&str> = match keys {
                    "/" => vec!["/"],
                    _ => keys.split(separators).filter(|k| !k.is_empty()).collect(),
                };
                let is_known = |key: &str| {
                    let key = if key == "<" { "<lt>" } else { key };
                    let prefix = match (context, prefix) {
                        ("operator", "di") => "i",
                        ("operator", "da") => "a",
                        ("operator", _) => "",
                        (_, " ") => "<Space>",
                        (_, prefix) => prefix,
                    };
                    let id = format!("{context}:{prefix}{key}");
                    known.contains(&id)
                        || known.contains(&format!("{id}{{char}}"))
                        // `i` and `a` start a text object.
                        || known.contains(&format!("{id}w"))
                };
                if title.contains("Operator") && keys == "d / c / y" {
                    continue;
                }
                assert!(names.iter().all(|k| is_known(k)), "{prefix}: the hint `{keys}` is unknown");
            }
        }
        // And one that is chosen after reading the hint.
        let mut ed = start();
        ed.press("d");
        ed.assert_screen("Delete Operator (d)");
        ed.press("<Esc>");
        ed.assert_not_on_screen("Delete Operator (d)");
        ed.press(" ");
        ed.assert_screen("Fuzzy file picker");
        ed.press("f");
        ed.assert_screen("File Picker");
    }

    ["normal:<Space>f", "normal:<Space>b"]
    fn a_file_is_opened_in_the_active_window_only() {
        let mut ed = start();
        ed.press("<C-w>v fother<CR>");
        assert_eq!(ed.windows(), ["main.rs", "other.txt"]);
        ed.press("<C-w>h bother<CR>");
        assert_eq!(ed.windows(), ["other.txt", "other.txt"]);
    }
}
