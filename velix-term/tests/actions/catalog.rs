//! Every action Velix offers its user, named `context:keys`.
//!
//! `coverage.rs` checks both directions: each action here is covered by a test, and pressing a
//! key that is not listed here does nothing. So a new key, command or option has to be added
//! here, and then needs a test.

/// Motions work alike in Normal mode, after an operator and in the Visual modes.
pub const MOTIONS: &[&str] = &[
    "h", "<Left>", "l", "<Right>", "j", "<Down>", "k", "<Up>",
    "w", "W", "b", "B", "e", "E", "ge", "gE",
    "0", "<Home>", "^", "$", "<End>",
    "gg", "G", "%", "}", "{",
    "f{char}", "F{char}", "t{char}", "T{char}", ";", ",",
    "]f", "[f", "]c", "[c",
    "'{mark}", "`{mark}",
    "{count}",
];

/// What follows `i` or `a` after an operator or in a Visual mode.
pub const TEXT_OBJECTS: &[&str] = &[
    "w", "W", "p", "(", ")", "b", "{", "}", "B", "[", "]", "<lt>", ">", "\"", "'", "`",
    "f", "c", "a", "m",
];

/// Keys that scroll, manage windows, open pickers and so on, in Normal and the Visual modes.
pub const COMMON: &[&str] = &[
    // Scrolling
    "<C-d>", "<C-u>", "<C-f>", "<C-b>", "<PageDown>", "<PageUp>", "<C-e>", "<C-y>",
    "zz", "zt", "zb",
    // Multiple cursors and syntax tree
    "<C-n>", "<A-j>", "<A-k>", "(", ")", "<A-,>", "<A-o>", "<A-i>",
    // Registers, marks and macros
    "\"{reg}", "m{mark}", "q{reg}", "q (stop)", "@{reg}", "@@",
    // Prompts and search
    ":", "/", "?", "n", "N", "*", "#",
    // Windows
    "<C-w>v", "<C-w>s", "<C-w>h", "<C-w>j", "<C-w>k", "<C-w>l", "<C-w>w", "<C-w>q", "<C-w>c",
    // Leader
    "<Space>e", "<Space>E", "<Space>f", "<Space>b", "<Space>/", "<Space>s", "<Space>d",
    "<Space>k", "<Space>r", "<Space>a", "<Space>?",
    // Language server
    "K", "gd", "gr", "]d", "[d",
    // Modes
    "v", "V", "<C-v>", "gv", "<Esc>",
    "J", "gJ",
];

const NORMAL: &[&str] = &[
    // Operators
    "d", "c", "y", ">", "<lt>", "gu", "gU", "g~",
    // Operators that only take their motion so far
    "=", "!", "gq", "gw", "gc", "g?", "zf",
    // Edits
    "D", "C", "Y", "x", "X", "s", "S", "r{char}", "R", "~",
    "p", "P", "u", "<C-r>", ".",
    // Insert
    "i", "I", "a", "A", "o", "O",
    "<Paste>",
];

/// The doubled operator that applies to whole lines, searching for where it ends, and giving up.
const OPERATOR: &[&str] = &[
    "d", "c", "y", ">", "<lt>", "=", "!", "q", "/", "?", "n", "N", "<Esc>", "<Paste>",
];

const VISUAL: &[&str] = &[
    "d", "x", "c", "y", "Y", ">", "<lt>", "~", "u", "U", "gu", "gU", "g~", "p", "P",
    "r{char}", "s", "S", "o", "<Paste>",
    // Operators that only end the selection so far
    "=", "!", "gq", "gw", "gc", "g?", "zf",
];

const VISUAL_BLOCK: &[&str] = &["I", "A"];

const INSERT: &[&str] = &[
    "{text}", "<CR>", "<Tab>", "<BS>", "<C-h>", "<Del>", "<C-w>",
    "<Left>", "<Right>", "<Up>", "<Down>", "<C-Space>", "<Esc>", "<C-c>", "<Paste>",
];

const REPLACE: &[&str] = &["{text}", "<Esc>", "<Paste>"];

const PROMPT: &[&str] = &["{text}", "<BS>", "<CR>", "<Esc>", "<Paste>"];

const EX: &[&str] = &[
    "w", "w {arg}", "write", "w!", "w! {arg}", "write!",
    "wa", "wall", "wa!", "wall!",
    "q", "quit", "q!", "quit!",
    "qa", "qall", "qa!", "qall!",
    "wq", "wq {arg}", "x", "xit", "wq!", "x!", "xit!",
    "wqa", "wqall", "xa", "xall", "wqa!", "wqall!", "xa!", "xall!",
    "e", "edit", "e!", "edit!", "e {arg}", "edit {arg}",
    "bn", "bnext", "bp", "bprev", "bprevious", "bd", "bdelete", "bd!", "bdelete!",
    "ls", "buffers",
    "set",
    "theme", "theme {arg}", "colorscheme", "colorscheme {arg}",
    "Ex", "Ex {arg}", "Explore", "E", "explorer",
    "lsp", "lsp-info", "LspInfo",
    "selfupdate", "SelfUpdate", "selfupdate!", "SelfUpdate!", "selfupdate {arg}",
    "checkupdate", "CheckUpdate", "check-update",
    "h", "help",
    "{line}", "s/", "%s/",
];

const SET: &[&str] = &[
    "number", "nu", "nonumber", "nonu",
    "relativenumber", "rnu", "norelativenumber", "nornu",
    "diagnostics", "nodiagnostics",
    "clipboard", "clipboard=",
    "tabstop", "tabstop=", "ts", "ts=",
    "scrolloff", "scrolloff=", "so", "so=",
    "explorer_position", "explorer_position=", "explorer", "explorer=",
    "update_check", "update_check=", "noupdate_check",
    "auto_install", "auto_install=", "noauto_install",
    "auto_update", "auto_update=", "noauto_update",
    "update_prerelease", "update_prerelease=", "noupdate_prerelease",
];

const EXPLORER: &[&str] = &[
    "j", "<Down>", "k", "<Up>", "<PageDown>", "<PageUp>", "<C-d>", "<C-u>", "gg", "G",
    "<CR>", "o", "l", "<Right>", "h", "<Left>", "<Space>", "p", "v", "s",
    "a", "r", "d", "y", "Y", "/", "H", ".", "R", "-", "<BS>", "C", "<lt>", ">",
    "<Esc>", "q", "?", ":",
    "<C-l>", "<C-h>",
    "<C-w>l", "<C-w>h", "<C-w>w", "<C-w><Left>", "<C-w><Right>", "<C-w>q", "<C-w>c",
];

const EXPLORER_PROMPT: &[&str] = &[
    "create {text}", "create <BS>", "create <C-u>", "create <CR>", "create <Esc>",
    "rename {text}", "rename <BS>", "rename <C-u>", "rename <CR>", "rename <Esc>",
    "delete {text}", "delete <BS>", "delete <C-u>", "delete <CR>", "delete <Esc>",
    "filter {text}", "filter <BS>", "filter <C-u>", "filter <CR>", "filter <Esc>",
    "<Paste>",
];

const PICKER: &[&str] = &[
    "{text}", "<BS>", "<CR>", "<Esc>", "<Paste>",
    "<Down>", "<Tab>", "<C-n>", "<C-j>", "<Up>", "<S-Tab>", "<C-p>", "<C-k>",
];

const COMPLETION: &[&str] = &[
    "<Down>", "<Tab>", "<C-n>", "<Up>", "<S-Tab>", "<C-p>", "<CR>", "<Esc>", "{other}",
];

const HOVER: &[&str] = &["<Esc>", "{other}"];
const HELP: &[&str] = &["<Esc>", "q", "<CR>"];

/// While a macro runs: interrupt it, type ahead, and paste (which is refused).
const MACRO: &[&str] = &["<C-c>", "{typeahead}", "<Paste>"];

const COMMAND_LINE: &[&str] = &[
    "velix", "velix {file}", "velix {files}", "velix {new file}", "velix {directory}",
    "velix -h", "velix --help", "velix -v", "velix --version", "velix --init-config",
    "velix --check-update", "velix --update", "velix --update --force",
];

/// What happens to the terminal and to files while the editor is open.
const OUTSIDE: &[&str] = &["resize", "file changed", "file deleted"];

/// All actions as (context, keys).
pub fn all() -> Vec<(&'static str, String)> {
    let mut all = Vec::new();
    let mut add = |context: &'static str, lists: &[&[&str]]| {
        for keys in lists.iter().flat_map(|list| list.iter()) {
            all.push((context, keys.to_string()));
        }
    };
    add("normal", &[MOTIONS, COMMON, NORMAL]);
    add("operator", &[MOTIONS, OPERATOR]);
    add("visual", &[MOTIONS, COMMON, VISUAL]);
    add("visual-line", &[MOTIONS, COMMON, VISUAL]);
    add("visual-block", &[MOTIONS, COMMON, VISUAL, VISUAL_BLOCK]);
    add("insert", &[INSERT]);
    add("replace", &[REPLACE]);
    add("command", &[PROMPT]);
    add("search", &[PROMPT]);
    add("regex", &[PROMPT]);
    add("ex", &[EX]);
    add("set", &[SET]);
    add("explorer", &[EXPLORER]);
    add("explorer-prompt", &[EXPLORER_PROMPT]);
    add("picker", &[PICKER]);
    add("completion", &[COMPLETION]);
    add("hover", &[HOVER]);
    add("help", &[HELP]);
    add("macro", &[MACRO]);
    add("shell", &[COMMAND_LINE]);
    add("outside", &[OUTSIDE]);
    for context in ["operator", "visual", "visual-line", "visual-block"] {
        for object in TEXT_OBJECTS {
            all.push((context, format!("i{object}")));
            all.push((context, format!("a{object}")));
        }
    }
    all
}
