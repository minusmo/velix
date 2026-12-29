//! Makes sure that nothing is missing from the other modules:
//!
//! * every action in the catalog is covered by a test,
//! * every key that is not in the catalog does nothing,
//! * every Ex command, option and command line flag in the source code is in the catalog.
//!
//! Together with the check in `harness::covering`, that a test really performs the actions it
//! names, this keeps the suite at 100% of the actions: a new key, command or option fails here
//! until it has an entry in the catalog and a test.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::catalog;
use crate::harness::{performed_by, Editor, Setup, Snapshot};
use crate::{
    cursors, disk, edits, ex, explorer, insert, lsp, motions, motions_ast, operators, options,
    pickers, registers, search, terminal, update, view, visual, visual_common,
};
use velix_vim::{keys_to_string, KeyCode, KeyEvent};

fn catalog_ids() -> BTreeSet<String> {
    catalog::all().into_iter().map(|(context, keys)| format!("{context}:{keys}")).collect()
}

/// The actions that the tests say they cover.
fn claimed() -> BTreeSet<String> {
    let tables = [
        cursors::CASES, cursors::SCENARIOS, cursors::syntax::CASES,
        disk::SCENARIOS,
        edits::CASES, edits::SCENARIOS,
        ex::CASES, ex::SCENARIOS,
        explorer::SCENARIOS,
        insert::CASES, insert::SCENARIOS,
        lsp::SCENARIOS,
        motions::CASES,
        motions_ast::CASES,
        operators::CASES, operators::SCENARIOS,
        options::SCENARIOS,
        pickers::SCENARIOS,
        registers::CASES, registers::SCENARIOS, registers::visual::CASES,
        search::CASES, search::SCENARIOS,
        terminal::SCENARIOS,
        update::SCENARIOS,
        view::SCENARIOS,
        visual::CASES, visual::SCENARIOS, visual::blocks::CASES,
        visual_common::SCENARIOS,
    ];
    let named = tables.into_iter().flatten().copied().flatten().map(|action| action.to_string());
    named.chain(visual::claims()).chain(visual_common::claims()).collect()
}

#[test]
fn every_action_is_covered_by_a_test() {
    let (catalog, claimed) = (catalog_ids(), claimed());
    let uncovered: Vec<&String> = catalog.difference(&claimed).collect();
    let unknown: Vec<&String> = claimed.difference(&catalog).collect();
    assert!(uncovered.is_empty(), "{} actions without a test: {uncovered:#?}", uncovered.len());
    assert!(unknown.is_empty(), "covered but not in the catalog: {unknown:#?}");
    println!("{} of {} actions are covered", claimed.len(), catalog.len());
}

// ---------------------------------------------------------------------------------------------
// Keys

/// How to get into every context: keys for the mode, and the start of an unfinished command.
const CONTEXTS: &[(&str, &[&str])] = &[
    ("", &["", "g", "z", "[", "]", "<C-w>", "<Space>", "\""]),
    ("", &["d", "dg", "d[", "d]", "di", "da", "c", "ci", "y", "ya", ">", "<lt>", "gu", "gU", "g~"]),
    ("", &["=", "!", "gq", "gw", "gc", "g?", "zf"]),
    ("v", &["", "g", "z", "[", "]", "<C-w>", "<Space>", "i", "a"]),
    ("V", &["", "g", "z", "[", "]", "<C-w>", "<Space>", "i", "a"]),
    ("<C-v>", &["", "g", "z", "[", "]", "<C-w>", "<Space>", "i", "a"]),
    ("i", &[""]),
    ("R", &[""]),
    (":", &["", "x"]),
    ("/", &["", "x"]),
    ("d/", &["", "x"]),
    ("Vs", &["", "x"]),
    ("<Space>f", &["", "a"]),
    ("<Space>?", &[""]),
    ("<Space>e", &["", "g", "<C-w>", "a", "r", "d", "/"]),
];

/// Letters, digits and signs, alone and with Ctrl or Alt, and the other keys.
fn every_key() -> Vec<KeyEvent> {
    use KeyCode::*;
    let mut keys: Vec<KeyEvent> = [
        Enter, Esc, Backspace, Delete, Tab, BackTab, Left, Right, Up, Down, Home, End, PageUp,
        PageDown,
    ]
    .map(KeyEvent::special)
    .into();
    for c in ' '..='~' {
        for (ctrl, alt) in [(false, false), (true, false), (false, true)] {
            keys.push(KeyEvent { code: Char(c), ctrl, alt });
        }
    }
    keys
}

/// Editors in which nearly every action changes something: there is text, a window and a file on
/// all sides, and something to undo, redo, repeat, select again, search for and play.
const BUSY_EDITORS: [fn() -> Editor; 2] = [
    || {
        let mut ed = Setup::new()
            .open("a.json", &"[1, 2, 3, 4],\n\n{ \"a\": [1, 2, 3, 4, 5] },\n".repeat(10))
            .open("b.txt", "b\n")
            .file("dir/c.txt", "c\n")
            .size(90, 12)
            .config("scrolloff = 0\n")
            .start();
        ed.press("<C-w>v<C-w>v<C-w>h");
        ed.press("jjma/3<CR>nqaqwvll<Esc>xxu12Gzzjf,;yl");
        ed
    },
    || {
        let mut ed = Setup::new()
            .open(
                "a.rs",
                "struct A { x: u8 }\n\nfn one() {}\n\nimpl A {\n    fn two(a: u8, b: u8) {\n        \
                 // `x <a \"b 'c (d [e {f gg h} i] j) k' l\" m> n` o\n        \
                 // `x <a \"b 'c (d [e {f gg h} i] j) k' l\" m> n` o\n    }\n}\n\n\
                 fn three() {}\n\nstruct B;\n",
            )
            .size(70, 18)
            .start();
        ed.press("7G0fg<A-j>");
        ed
    },
];

/// Keys that do something although the catalog does not know them.
fn surprises(
    busy_editor: fn() -> Editor,
    mode: &str,
    prefix: &str,
    catalog: &BTreeSet<String>,
) -> Vec<String> {
    let start = || {
        let mut ed = busy_editor();
        ed.press(mode);
        ed.app.status_message.clear();
        ed.draw();
        let cancelled = ed.snapshot();
        ed.press(prefix);
        let before = ed.snapshot();
        (ed, cancelled, before)
    };
    let known = |ed: &Editor, key| performed_by(&ed.app, key).iter().any(|a| catalog.contains(a));
    let after = |key| -> Snapshot {
        let (mut ed, ..) = start();
        ed.press_key(key);
        ed.snapshot()
    };

    let mut surprises = Vec::new();
    let (mut ed, mut cancelled, mut before) = start();
    for key in every_key() {
        let starts_a_command = performed_by(&ed.app, key).iter().any(|action| {
            let next = catalog.range(action.clone()..).next();
            next.is_some_and(|id| id.starts_with(action.as_str()))
        });
        if known(&ed, key) || starts_a_command {
            continue;
        }
        ed.press_key(key);
        let now = ed.snapshot();
        if now == before {
            continue;
        }
        if now == cancelled {
            ed.press(prefix);
            if ed.snapshot() == before {
                continue;
            }
        }
        (ed, cancelled, before) = start();
        // Some contexts ignore Ctrl or Alt.
        let plain = KeyEvent { ctrl: false, alt: false, ..key };
        if now != cancelled && !(known(&ed, plain) && after(plain) == now) {
            surprises.push(format!("{mode}{prefix}{}", keys_to_string(&[key])));
        }
    }
    surprises
}

#[test]
fn a_key_that_is_not_in_the_catalog_does_nothing() {
    let catalog = catalog_ids();
    let mut setups = Vec::new();
    for editor in BUSY_EDITORS {
        for (mode, prefixes) in CONTEXTS {
            setups.extend(prefixes.iter().map(|prefix| (editor, mode, prefix)));
        }
    }
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                while let Some((editor, mode, prefix)) = setups.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let keys = surprises(*editor, mode, prefix, &catalog);
                    found.lock().unwrap().extend(keys);
                }
            });
        }
    });
    let found = found.into_inner().unwrap();
    assert!(found.is_empty(), "these keys do something but are not in the catalog: {found:#?}");
}

// ---------------------------------------------------------------------------------------------
// Names in the source code

/// The string literals in the patterns of the `match` that starts after `start` in `source`.
fn patterns(source: &str, start: &str, end: &str) -> BTreeSet<String> {
    let after = source.split_once(start).unwrap_or_else(|| panic!("`{start}` is gone")).1;
    let block = after.split_once(end).unwrap_or_else(|| panic!("`{end}` is gone")).0;
    block
        .lines()
        .map(str::trim)
        .filter_map(|line| line.starts_with('"').then(|| line.split_once("=>")).flatten())
        .map(|(pattern, _)| pattern)
        .flat_map(|pattern| pattern.split('"').skip(1).step_by(2))
        .map(String::from)
        .collect()
}

/// The names of the actions of one context, without what follows them.
fn names(context: &str, name: impl Fn(&str) -> &str) -> BTreeSet<String> {
    catalog::all()
        .iter()
        .filter(|(c, _)| *c == context)
        .map(|(_, keys)| name(keys).to_string())
        .collect()
}

#[test]
fn every_ex_command_is_in_the_catalog() {
    let source = include_str!("../../../velix-vim/src/ex.rs");
    let commands = patterns(source, "match cmd {", "_ => ExCommand::Unknown");
    let mut known = names("ex", |keys| keys.split(' ').next().unwrap());
    // These are not matched by name.
    for special in ["{line}", "s/", "%s/"] {
        assert!(known.remove(special));
    }
    assert_eq!(commands, known);
}

#[test]
fn every_option_is_in_the_catalog() {
    let source = include_str!("../../src/app.rs");
    let options = patterns(source, "match name.as_str() {", "if changed {");
    assert_eq!(options, names("set", |keys| keys.trim_end_matches('=')));
}

#[test]
fn every_command_line_flag_is_in_the_catalog() {
    let source = include_str!("../../src/main.rs");
    let flags = patterns(source, "match arg.as_str() {", "_ => files.push");
    let command_lines = names("shell", |keys| keys);
    let words = command_lines.iter().flat_map(|line| line.split(' '));
    assert_eq!(flags, words.filter(|word| word.starts_with('-')).map(String::from).collect());
}
