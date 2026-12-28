//! `:set` and `:theme`. Both are remembered in the config file.

use std::collections::BTreeSet;
use std::fs;

use crate::harness::{Editor, Setup};
use ratatui::style::Color;
use velix_term::config::Config;

const TEXT: &str = "one\ntwo\nthree\nfour\n";

fn start() -> Editor {
    Setup::new().open("a.txt", TEXT).start()
}

fn saved(ed: &Editor) -> Config {
    Config::load(&ed.config_path).unwrap()
}

/// What is left of the first lines of text on the screen.
fn gutter(ed: &Editor) -> Vec<String> {
    let lines = ed.screen_lines();
    TEXT.lines()
        .zip(&lines)
        .map(|(text, row)| row.split_once(text).unwrap().0.trim().to_string())
        .collect()
}

#[test]
fn mistakes_in_the_config_file_are_reported() {
    let ed = Setup::new().config("[lsp.klingon]\ncommand = \"kls\"\n").start();
    ed.assert_status("unknown [lsp.*] language(s): klingon");
    let ed = Setup::new().config("scrolloff = \"many\"\n").start();
    ed.assert_status("Config error");
    let ed = Setup::new().config("scrolloff = 3\n").start();
    assert_eq!(ed.status(), Setup::new().start().status(), "no complaint about a good file");
}

crate::scenarios! {
    ["ex:set", "set:number", "set:nu", "set:nonumber", "set:nonu",
     "set:relativenumber", "set:rnu", "set:norelativenumber", "set:nornu"]
    fn line_numbers() {
        for [number, nonumber, relative, norelative] in [
            ["number", "nonumber", "relativenumber", "norelativenumber"],
            ["nu", "nonu", "rnu", "nornu"],
        ] {
            let mut ed = start();
            ed.press("jj");
            assert_eq!(gutter(&ed), ["2", "1", "3", "1"]);
            ed.press(&format!(":set {norelative}<CR>"));
            assert_eq!(gutter(&ed), ["1", "2", "3", "4"]);
            assert!(!saved(&ed).relativenumber);
            ed.press(&format!(":set {nonumber}<CR>"));
            assert_eq!(gutter(&ed), ["", "", "", ""]);
            assert!(!saved(&ed).number);
            ed.press(&format!(":set {number}<CR>:set {relative}<CR>"));
            assert_eq!(gutter(&ed), ["2", "1", "3", "1"]);
            assert!(saved(&ed).number && saved(&ed).relativenumber);
        }
    }

    ["set:clipboard=", "set:clipboard"]
    fn clipboard() {
        let mut ed = start();
        ed.press(":set clipboard=<CR>yy");
        assert_eq!(ed.clipboard.text(), None);
        assert_eq!(saved(&ed).clipboard, "");
        for value in ["unnamedplus", "unnamed"] {
            ed.press(&format!(":set clipboard=none<CR>:set clipboard={value}<CR>:set clipboard<CR>"));
            ed.assert_status("clipboard=unnamedplus");
            assert_eq!(saved(&ed).clipboard, "unnamedplus");
        }
        ed.press("yy");
        assert_eq!(ed.clipboard.text().as_deref(), Some("one\n"));
        ed.press(":set clipboard=foo<CR>");
        ed.assert_status("Unknown clipboard value 'foo'");
    }

    ["set:tabstop=", "set:ts=", "set:tabstop", "set:ts"]
    fn tabstop() {
        for option in ["tabstop", "ts"] {
            let mut ed = start();
            ed.press(&format!(":set {option}<CR>"));
            ed.assert_status("tabstop=4");
            ed.press(&format!(":set {option}=2<CR>>>"));
            assert_eq!(ed.text(), format!("  {TEXT}"));
            assert_eq!(saved(&ed).tabstop, 2);
            ed.press(&format!("0i<Tab><Esc>:set {option}<CR>"));
            assert_eq!(ed.text(), format!("    {TEXT}"));
            ed.assert_status("tabstop=2");
        }
    }

    ["set:scrolloff=", "set:so=", "set:scrolloff", "set:so"]
    fn scrolloff() {
        for option in ["scrolloff", "so"] {
            let text: String = (1..=60).map(|n| format!("line {n}\n")).collect();
            let mut ed = Setup::new().open("a.txt", &text).start();
            ed.press(&format!(":set {option}<CR>"));
            ed.assert_status("scrolloff=5");
            ed.press("30Gzt");
            ed.assert_screen("line 25 ");
            ed.press(&format!(":set {option}=0<CR>30Gzt"));
            ed.assert_not_on_screen("line 29 ");
            ed.assert_status("scrolloff=0");
            assert_eq!(saved(&ed).scrolloff, 0);
        }
    }

    ["set:explorer_position=", "set:explorer=", "set:explorer_position", "set:explorer"]
    fn explorer_position() {
        for option in ["explorer_position", "explorer"] {
            let mut ed = start();
            ed.press(" e<Esc>");
            let at = |ed: &Editor| ed.screen_lines()[0].find("project/").unwrap();
            assert!(at(&ed) < 20);
            ed.press(&format!(":set {option}=right<CR>"));
            assert!(at(&ed) > 50);
            assert_eq!(saved(&ed).explorer.position.as_str(), "right");
            ed.press(&format!(":set {option}<CR>"));
            ed.assert_status("explorer_position=right");
            ed.press(&format!(":set {option}=left<CR>"));
            assert!(at(&ed) < 20);
            ed.press(&format!(":set {option}=middle<CR>"));
            ed.assert_status("Unknown explorer_position 'middle'");
        }
    }

    ["set:update_check", "set:update_check=", "set:noupdate_check",
     "set:auto_install", "set:auto_install=", "set:noauto_install",
     "set:auto_update", "set:auto_update=", "set:noauto_update",
     "set:update_prerelease", "set:update_prerelease=", "set:noupdate_prerelease"]
    fn updates() {
        type Value = fn(&Config) -> bool;
        let options: [(&str, &str, Value); 4] = [
            ("update_check", "update_check", |config| config.update.check),
            ("auto_install", "auto_install", |config| config.update.auto_install),
            ("auto_update", "auto_install", |config| config.update.auto_install),
            ("update_prerelease", "update_prerelease", |config| config.update.include_prerelease),
        ];
        for (option, name, value) in options {
            let mut ed = start();
            for (command, expected) in [
                (format!("no{option}"), false),
                (option.to_string(), true),
                (format!("{option}=off"), false),
                (format!("{option}=on"), true),
                (format!("{option}=0"), false),
                (format!("{option}=1"), true),
                (format!("{option}=false"), false),
                (format!("{option}=true"), true),
            ] {
                ed.press(&format!(":set {command}<CR>"));
                ed.assert_status(&format!("{name}={expected}"));
                assert_eq!(value(&saved(&ed)), expected, "after :set {command}");
            }
            ed.press(&format!(":set {option}=maybe<CR>"));
            ed.assert_status(&format!("Unknown {name} 'maybe'"));
            assert!(value(&saved(&ed)));
        }
    }

    ["ex:set"]
    fn an_unknown_option_is_reported() {
        let mut ed = start();
        ed.press(":set foo=1<CR>");
        ed.assert_status("Option 'foo'=1 not recognized");
        ed.press(":set<CR>");
        ed.assert_status("Usage: :set");
    }

    ["ex:theme {arg}", "ex:colorscheme {arg}", "ex:theme", "ex:colorscheme"]
    fn theme() {
        for command in ["theme", "colorscheme"] {
            let mut ed = start();
            let background = |ed: &Editor| ed.buffer()[(50, 10)].bg;
            let default = background(&ed);
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for name in ["monochrome", "catppuccin", "tokyonight", "gruvbox", "helix"] {
                ed.press(&format!(":{command} {name}<CR>"));
                ed.assert_status(&format!("Theme switched to {name}"));
                assert_eq!(saved(&ed).theme, name);
                assert_ne!(background(&ed), Color::Reset);
                seen.insert(format!("{:?}", background(&ed)));
            }
            assert_eq!(seen.len(), 5, "every theme looks different");
            ed.press(&format!(":{command} foo<CR>"));
            ed.assert_status("Unknown theme 'foo'");
            assert_eq!(saved(&ed).theme, "helix");
            ed.press(&format!(":{command}<CR>"));
            assert_eq!(background(&ed), default);
        }
    }

    ["ex:set", "ex:theme {arg}"]
    fn settings_are_still_there_after_a_restart() {
        let mut ed = start();
        ed.press(":set nonu<CR>:set nornu<CR>:set tabstop=8<CR>:theme gruvbox<CR>");
        let config = fs::read_to_string(&ed.config_path).unwrap();
        // What the user wrote about other things stays.
        assert!(config.contains("[lsp.rust]"), "{config}");
        let first_table = config.find('[').unwrap();
        let mut again = Setup::new().open("a.txt", TEXT).config(&config[..first_table]).start();
        assert_eq!(gutter(&again), ["", "", "", ""]);
        assert_eq!(again.buffer()[(50, 10)].bg, ed.buffer()[(50, 10)].bg);
        again.press(">>");
        assert_eq!(again.text(), format!("        {TEXT}"));
    }
}
