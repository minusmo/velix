//! Drives the real `App` the way the event loop in `main.rs` does: every key goes through
//! `handle_crossterm_key`, running macros are stepped to their end, and a frame is drawn after
//! each key. Only three things outside the process boundary are replaced: the terminal (an
//! in-memory backend), the system clipboard (so tests never touch the user's), and the language
//! server (`mock_lsp.py`, a real process that speaks the real protocol).
//!
//! It also logs which user action each key performed, e.g. `normal:dd` or `explorer:a`, so that
//! a test which claims to cover an action fails unless that action was really performed.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode as CtKeyCode, KeyEvent as CtKeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::Terminal;
use tempfile::TempDir;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use velix_core::{Range, Selection};
use velix_lsp::LspEvent;
use velix_term::app::App;
use velix_term::explorer::ExplorerPrompt;
use velix_term::ui;
use velix_vim::{keys_to_string, parse_key_sequence, Clipboard, KeyCode, KeyEvent, Mode};

const LANGUAGES: &[&str] = &[
    "rust", "python", "javascript", "json", "go", "c", "toml", "java", "zig",
];

/// Generous, because it only bounds how long a failing test takes.
const LSP_TIMEOUT: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------------------------------------
// Which actions were performed

thread_local! {
    static PERFORMED: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

pub fn record(action: impl Into<String>) {
    PERFORMED.with(|p| p.borrow_mut().insert(action.into()));
}

/// Run a test and check that it performed every action it claims to cover.
pub fn covering<A: AsRef<str>>(actions: impl IntoIterator<Item = A>, test: impl FnOnce()) {
    PERFORMED.with(|p| p.borrow_mut().clear());
    test();
    PERFORMED.with(|p| {
        let performed = p.borrow();
        for action in actions {
            let action = action.as_ref();
            assert!(
                performed.contains(action),
                "the test claims to cover `{action}` but only performed {performed:?}"
            );
        }
    });
}

/// Define `#[test]`s together with the actions each one covers.
#[macro_export]
macro_rules! scenarios {
    ($([$($action:literal),+ $(,)?] fn $name:ident() $body:block)*) => {
        $(
            #[test]
            fn $name() {
                $crate::harness::covering([$($action),+], || $body);
            }
        )*
        pub const SCENARIOS: &[&[&str]] = &[$(&[$($action),+]),*];
    };
}

/// Define one `#[test]` per line: the actions covered, the text before (`|` marks each cursor),
/// the keys to press, and the state after as described at `Editor::state`.
#[macro_export]
macro_rules! cases {
    (in $file:literal; $($name:ident [$($action:literal),+ $(,)?] $before:literal, $keys:literal => $after:literal;)*) => {
        $(
            #[test]
            fn $name() {
                $crate::harness::covering([$($action),+], || {
                    let mut ed = $crate::harness::Editor::with_file($file, $before);
                    ed.press($keys);
                    assert_eq!(ed.state(), $after, "after pressing {}", $keys);
                });
            }
        )*
        pub const CASES: &[&[&str]] = &[$(&[$($action),+]),*];
        /// (file, text before, keys, state after), for the checks that span all cases.
        #[allow(dead_code)]
        pub const CASE_DATA: &[(&str, &str, &str, &str)] = &[$(($file, $before, $keys, $after)),*];
    };
}

// ---------------------------------------------------------------------------------------------
// Fake clipboard

#[derive(Clone, Default)]
pub struct FakeClipboard {
    text: Rc<RefCell<Option<String>>>,
}

impl FakeClipboard {
    pub fn text(&self) -> Option<String> {
        self.text.borrow().clone()
    }

    /// Another program copies `text`.
    pub fn copy_elsewhere(&self, text: &str) {
        *self.text.borrow_mut() = Some(text.into());
    }
}

impl Clipboard for FakeClipboard {
    fn get(&mut self) -> Result<Option<String>, String> {
        Ok(self.text())
    }

    fn set(&mut self, text: &str) -> Result<(), String> {
        self.copy_elsewhere(text);
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Editor

/// A project directory and how to start the editor in it.
pub struct Setup {
    files: Vec<(String, String)>,
    args: Vec<String>,
    config: String,
    lsp: bool,
    size: (u16, u16),
}

impl Setup {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            args: Vec::new(),
            config: String::new(),
            lsp: false,
            size: (100, 30),
        }
    }

    /// Put a file into the project without opening it. A name ending in `/` is a directory.
    pub fn file(mut self, name: &str, content: &str) -> Self {
        self.files.push((name.into(), content.into()));
        self
    }

    /// Start the editor with `name` on its command line.
    pub fn arg(mut self, name: &str) -> Self {
        self.args.push(name.into());
        self
    }

    /// Put a file into the project and open it.
    pub fn open(self, name: &str, content: &str) -> Self {
        self.file(name, content).arg(name)
    }

    /// Top-level keys for `config.toml`.
    pub fn config(mut self, toml: &str) -> Self {
        self.config.push_str(toml);
        self
    }

    /// Run `mock_lsp.py` for Rust files.
    pub fn lsp(mut self) -> Self {
        self.lsp = true;
        self
    }

    pub fn size(mut self, width: u16, height: u16) -> Self {
        self.size = (width, height);
        self
    }

    pub fn start(self) -> Editor {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let root = base.join("project");
        fs::create_dir(&root).unwrap();
        for (name, content) in &self.files {
            let path = root.join(name);
            if name.ends_with('/') {
                fs::create_dir_all(&path).unwrap();
            } else {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, content).unwrap();
            }
        }

        let mut config = self.config;
        for lang in LANGUAGES {
            if self.lsp && *lang == "rust" {
                let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/actions/mock_lsp.py");
                config.push_str(&format!(
                    "\n[lsp.rust]\ncommand = \"python3\"\nargs = [\"-u\", {script:?}]\n"
                ));
            } else {
                // Never start a server that happens to be installed on this machine.
                config.push_str(&format!("\n[lsp.{lang}]\nenabled = false\n"));
            }
        }
        let config_path = base.join("config/velix/config.toml");
        fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        fs::write(&config_path, config).unwrap();

        let runtime = self.lsp.then(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap()
        });
        let guard = runtime.as_ref().map(|rt| rt.enter());
        let (lsp_tx, lsp_rx) = mpsc::unbounded_channel();
        let args: Vec<PathBuf> = self.args.iter().map(|a| root.join(a)).collect();
        let app = App::new_with_config(root.clone(), &args, lsp_tx, Some(config_path.clone()));
        drop(guard);
        let mut app = app.unwrap();
        let clipboard = FakeClipboard::default();
        app.vim.registers.set_clipboard(Box::new(clipboard.clone()));
        let mut editor = Editor {
            app,
            clipboard,
            terminal: Terminal::new(TestBackend::new(self.size.0, self.size.1)).unwrap(),
            root,
            config_path,
            lsp_rx,
            runtime,
            _temp: temp,
        };
        editor.draw();
        editor
    }
}

pub struct Editor {
    pub app: App,
    pub clipboard: FakeClipboard,
    pub root: PathBuf,
    pub config_path: PathBuf,
    terminal: Terminal<TestBackend>,
    lsp_rx: mpsc::UnboundedReceiver<LspEvent>,
    runtime: Option<Runtime>,
    _temp: TempDir,
}

/// Everything a user could notice.
#[derive(PartialEq)]
pub struct Snapshot {
    screen: Buffer,
    texts: Vec<String>,
    clipboard: Option<String>,
    quit: bool,
    pub files: Vec<(PathBuf, Vec<u8>)>,
}

impl Editor {
    /// Open `a.txt` with this text; `|` marks where the cursors are.
    pub fn new(marked: &str) -> Self {
        Self::with_file("a.txt", marked)
    }

    pub fn with_file(name: &str, marked: &str) -> Self {
        let mut editor = Setup::new().open(name, &marked.replace('|', "")).start();
        editor.put_cursors(marked);
        editor
    }

    /// Put a cursor at every `|` of `marked`, which otherwise is the text of the buffer.
    pub fn put_cursors(&mut self, marked: &str) {
        let cursors: Vec<usize> = marked
            .chars()
            .enumerate()
            .filter(|(_, c)| *c == '|')
            .enumerate()
            .map(|(nth, (pos, _))| pos - nth)
            .collect();
        assert_eq!(marked.replace('|', ""), self.text());
        if !cursors.is_empty() {
            let ranges = cursors.into_iter().map(Range::point).collect();
            self.app.active_doc_mut().selection = Selection::new(ranges, 0);
        }
        self.draw();
    }

    // --- Input -------------------------------------------------------------------------------

    /// Press keys in Vim notation (`ciwfoo<Esc>`). Like the event loop, let every macro they
    /// start run to its end, and draw after each key.
    pub fn press(&mut self, keys: &str) {
        for key in parse_key_sequence(keys) {
            self.press_key(key);
            self.run_macro();
        }
    }

    /// Press keys without giving a running macro any time in between.
    pub fn press_quickly(&mut self, keys: &str) {
        for key in parse_key_sequence(keys) {
            self.press_key(key);
        }
    }

    pub fn press_key(&mut self, key: KeyEvent) {
        for action in performed_by(&self.app, key) {
            record(action);
        }
        let guard = self.runtime.as_ref().map(|rt| rt.enter());
        self.app.handle_crossterm_key(to_crossterm(key));
        drop(guard);
        self.draw();
    }

    pub fn run_macro(&mut self) {
        while self.app.macro_running() {
            self.app.step_macro();
            self.draw();
        }
    }

    /// Paste into the terminal (bracketed paste).
    pub fn paste(&mut self, text: &str) {
        let context = match context(&self.app).0 {
            "completion" => "insert",
            context => context,
        };
        record(format!("{context}:<Paste>"));
        self.app.handle_paste(text);
        self.draw();
    }

    /// Let the periodic check for changes on disk run until it considers them settled.
    pub fn poll_disk(&mut self) {
        self.app.poll_disk();
        self.app.poll_disk();
        self.draw();
    }

    /// Handle messages from the language server until `done`.
    pub fn wait_for_lsp(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + LSP_TIMEOUT;
        while !done(self) {
            let runtime = self.runtime.as_ref().expect("started with Setup::lsp");
            let left = deadline.saturating_duration_since(Instant::now());
            let event = runtime.block_on(async {
                tokio::time::timeout(left, self.lsp_rx.recv()).await
            });
            let Ok(Some(event)) = event else {
                panic!("no {what}; status: {}\n{}", self.status(), self.screen());
            };
            let _guard = runtime.enter();
            self.app.handle_lsp_event(event);
            drop(_guard);
            self.draw();
        }
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        record("outside:resize");
        self.terminal.backend_mut().resize(width, height);
        self.draw();
    }

    pub fn draw(&mut self) {
        let app = &mut self.app;
        self.terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    }

    // --- Buffers -----------------------------------------------------------------------------

    pub fn text(&self) -> String {
        self.app.active_doc().text.to_string()
    }

    /// The text with every selection shown: `|` is a cursor, `«ab|»` a selection with the
    /// cursor at its end and `«|ab»` one with the cursor at its start.
    pub fn state(&self) -> String {
        let doc = self.app.active_doc();
        let mut marks: Vec<(usize, u8, &str)> = Vec::new();
        for r in doc.selection.iter() {
            if r.is_empty() {
                marks.push((r.head, 1, "|"));
            } else if r.head > r.anchor {
                marks.push((r.from(), 2, "«"));
                marks.push((r.to(), 0, "|»"));
            } else {
                marks.push((r.from(), 2, "«|"));
                marks.push((r.to(), 0, "»"));
            }
        }
        marks.sort();
        let mut out = String::new();
        let mut marks = marks.into_iter().peekable();
        for (pos, c) in doc.text.chars().map(Some).chain([None]).enumerate() {
            while let Some((_, _, mark)) = marks.next_if(|(at, _, _)| *at == pos) {
                out.push_str(mark);
            }
            out.extend(c);
        }
        out
    }

    /// Line and column of the primary cursor, as shown in the status line.
    pub fn cursor(&self) -> (usize, usize) {
        let line = self.status_line();
        let (_, position) = line.rsplit_once("Ln ").unwrap_or_else(|| panic!("{line}"));
        let (row, rest) = position.split_once(", Col ").unwrap();
        let (column, _) = rest.split_once(' ').unwrap();
        (row.parse().unwrap(), column.parse().unwrap())
    }

    pub fn mode(&self) -> Mode {
        self.app.mode()
    }

    pub fn status(&self) -> &str {
        &self.app.status_message
    }

    /// Name of the file in the active window.
    pub fn file_name(&self) -> String {
        self.app.active_doc().display_name()
    }

    /// Names of the files in all windows, in order.
    pub fn windows(&self) -> Vec<String> {
        self.app
            .panes
            .iter()
            .map(|p| self.app.doc_by_id(p.doc_id).unwrap().display_name())
            .collect()
    }

    // --- Screen ------------------------------------------------------------------------------

    pub fn buffer(&self) -> &Buffer {
        self.terminal.backend().buffer()
    }

    pub fn screen_lines(&self) -> Vec<String> {
        let buffer = self.buffer();
        (0..buffer.area.height)
            .map(|y| (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    pub fn screen(&self) -> String {
        self.screen_lines().join("\n")
    }

    pub fn status_line(&self) -> String {
        let lines = self.screen_lines();
        lines[lines.len() - 2].clone()
    }

    /// The bottom line, which shows prompts and messages.
    pub fn command_line(&self) -> String {
        self.screen_lines().pop().unwrap()
    }

    #[track_caller]
    pub fn assert_screen(&self, expected: &str) {
        assert!(
            self.screen().contains(expected),
            "`{expected}` is not on the screen:\n{}",
            self.screen()
        );
    }

    #[track_caller]
    pub fn assert_not_on_screen(&self, unexpected: &str) {
        assert!(
            !self.screen().contains(unexpected),
            "`{unexpected}` is on the screen:\n{}",
            self.screen()
        );
    }

    #[track_caller]
    pub fn assert_status(&self, expected: &str) {
        assert!(
            self.status().contains(expected),
            "expected a message with `{expected}`, got `{}`",
            self.status()
        );
    }

    // --- Disk --------------------------------------------------------------------------------

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    /// Another program writes a file.
    pub fn write_elsewhere(&self, name: &str, content: &str) {
        record("outside:file changed");
        fs::write(self.path(name), content).unwrap();
    }

    /// Another program deletes a file.
    pub fn delete_elsewhere(&self, name: &str) {
        record("outside:file deleted");
        fs::remove_file(self.path(name)).unwrap();
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).exists()
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut files = Vec::new();
        collect_files(&self.root, &self.root, &mut files);
        files.sort();
        Snapshot {
            screen: self.buffer().clone(),
            texts: self.app.documents.iter().map(|d| d.text.to_string()).collect(),
            clipboard: self.clipboard.text(),
            quit: self.app.should_quit,
            files,
        }
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = path.strip_prefix(root).unwrap().to_path_buf();
        if path.is_dir() {
            out.push((name, Vec::new()));
            collect_files(root, &path, out);
        } else {
            out.push((name, fs::read(&path).unwrap()));
        }
    }
}

fn to_crossterm(key: KeyEvent) -> CtKeyEvent {
    let mut modifiers = KeyModifiers::NONE;
    let code = match key.code {
        KeyCode::Char(c) => {
            if c.is_uppercase() {
                modifiers |= KeyModifiers::SHIFT;
            }
            CtKeyCode::Char(c)
        }
        KeyCode::Enter => CtKeyCode::Enter,
        KeyCode::Esc => CtKeyCode::Esc,
        KeyCode::Backspace => CtKeyCode::Backspace,
        KeyCode::Delete => CtKeyCode::Delete,
        KeyCode::Tab => CtKeyCode::Tab,
        KeyCode::BackTab => {
            modifiers |= KeyModifiers::SHIFT;
            CtKeyCode::BackTab
        }
        KeyCode::Left => CtKeyCode::Left,
        KeyCode::Right => CtKeyCode::Right,
        KeyCode::Up => CtKeyCode::Up,
        KeyCode::Down => CtKeyCode::Down,
        KeyCode::Home => CtKeyCode::Home,
        KeyCode::End => CtKeyCode::End,
        KeyCode::PageUp => CtKeyCode::PageUp,
        KeyCode::PageDown => CtKeyCode::PageDown,
    };
    if key.ctrl {
        modifiers |= KeyModifiers::CONTROL;
    }
    if key.alt {
        modifiers |= KeyModifiers::ALT;
    }
    CtKeyEvent::new(code, modifiers)
}

// ---------------------------------------------------------------------------------------------
// Naming actions

/// The actions `key` performs in the current state, as `context:keys`. Keys that take any
/// character are named after what they take, e.g. `normal:f{char}`.
pub fn performed_by(app: &App, key: KeyEvent) -> Vec<String> {
    let name = match key {
        KeyEvent { code: KeyCode::Char(' '), ctrl: false, alt: false } => "<Space>".into(),
        key => keys_to_string(&[key]),
    };
    let (context, prefix) = context(app);
    let mut actions = Vec::new();

    if context == "completion" && !is_completion_key(&name) {
        // Any other key closes the popup and does what it normally does.
        actions.push("completion:{other}".into());
        actions.push(format!("insert:{}", typed(&name)));
        return actions;
    }
    if app.hover_popup.is_some() && context == "normal" {
        if name == "<Esc>" {
            return vec!["hover:<Esc>".into()];
        }
        actions.push("hover:{other}".into());
    }

    let takes_text = matches!(
        context,
        "insert" | "replace" | "command" | "search" | "regex" | "picker" | "explorer-prompt"
    );
    let name = if takes_text {
        typed(&name).to_string()
    } else if context == "macro" {
        if name == "<C-c>" { name } else { "{typeahead}".into() }
    } else if name == "<Esc>" || (context == "explorer" && prefix == "g" && name != "g") {
        // Gives up the unfinished command and does its own work.
        name
    } else {
        // After a prefix it does not matter whether Ctrl or Alt is still held down.
        let name = if prefix.is_empty() { name } else { without_modifier(name) };
        match prefix.as_str() {
            "f" | "F" | "t" | "T" | "r" => format!("{prefix}{{char}}"),
            "m" | "'" | "`" => format!("{prefix}{{mark}}"),
            "\"" | "q" => format!("{prefix}{{reg}}"),
            "@" if name == "@" => "@@".into(),
            "@" => "@{reg}".into(),
            "" if name == "q" && app.vim.recording_register().is_some() => "q (stop)".into(),
            "" if name.parse::<u32>().is_ok() && (name != "0" || in_count(app)) => "{count}".into(),
            _ => format!("{prefix}{name}"),
        }
    };

    if context == "command" && name == "<CR>" {
        actions.extend(ex_actions(&app.vim.prompt_buffer));
    }
    if context == "explorer-prompt" {
        let kind = match app.explorer.as_ref().and_then(|e| e.prompt.as_ref()) {
            Some(ExplorerPrompt::Create { .. }) => "create",
            Some(ExplorerPrompt::Rename { .. }) => "rename",
            Some(ExplorerPrompt::Delete { .. }) => "delete",
            Some(ExplorerPrompt::Filter { .. }) => "filter",
            None => unreachable!("the context says there is a prompt"),
        };
        actions.push(format!("{context}:{kind} {name}"));
    }
    actions.push(format!("{context}:{name}"));
    actions
}

fn without_modifier(name: String) -> String {
    let inside = name.strip_prefix("<C-").or_else(|| name.strip_prefix("<A-"));
    match inside.and_then(|rest| rest.strip_suffix('>')) {
        Some(key) if key.chars().count() == 1 => key.into(),
        _ => name,
    }
}

fn is_completion_key(name: &str) -> bool {
    matches!(
        name,
        "<Esc>" | "<Down>" | "<Tab>" | "<Up>" | "<S-Tab>" | "<C-n>" | "<C-p>" | "<CR>"
    )
}

/// Where the next key goes, and the keys of the unfinished command it continues.
fn context(app: &App) -> (&'static str, String) {
    let plain = |context| (context, String::new());
    if app.macro_running() {
        return plain("macro");
    }
    if app.help_popup {
        return plain("help");
    }
    if app.picker.is_some() {
        return plain("picker");
    }
    if app.explorer_open && app.explorer_focused {
        let explorer = app.explorer.as_ref().unwrap();
        if explorer.prompt.is_some() {
            return plain("explorer-prompt");
        }
        let prefix = if explorer.pending_ctrl_w {
            "<C-w>"
        } else if explorer.pending_g {
            "g"
        } else {
            ""
        };
        return ("explorer", prefix.into());
    }
    if app.completion_popup.is_some() {
        return plain("completion");
    }
    let (operator, prefix, _) = pending(app);
    let context = match app.mode() {
        Mode::Normal if operator => "operator",
        Mode::Normal => "normal",
        Mode::Visual => "visual",
        Mode::VisualLine => "visual-line",
        Mode::VisualBlock => "visual-block",
        Mode::Insert => "insert",
        Mode::Replace => "replace",
        Mode::Command => "command",
        Mode::Search { .. } => "search",
        Mode::MultiCursorRegex { .. } => "regex",
    };
    (context, prefix)
}

/// Read the unfinished command from what the status line shows of it: whether there is an
/// operator, the prefix after it, and whether a count was being typed.
fn pending(app: &App) -> (bool, String, bool) {
    let shown = app.vim.pending_display();
    if shown == "\"" {
        return (false, shown, false);
    }
    let mut rest = shown.as_str();
    if let Some(after) = rest.strip_prefix('"') {
        let mut chars = after.chars();
        chars.next();
        rest = chars.as_str();
    }
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mut count = digits(rest);
    rest = &rest[count..];
    let operator = ["gu", "gU", "g~", "gq", "gw", "gc", "g?", "zf", "d", "c", "y", ">", "<", "=", "!"]
        .into_iter()
        .find(|op| rest.starts_with(op) && rest != "<C-w>" && rest != "<Space>");
    if let Some(op) = operator {
        rest = &rest[op.len()..];
        count = digits(rest);
        rest = &rest[count..];
    }
    (operator.is_some(), rest.to_string(), count > 0)
}

fn in_count(app: &App) -> bool {
    pending(app).2
}

/// A typed character is an action of its own kind, whichever character it is.
fn typed(name: &str) -> &str {
    let special = name.len() > 1 && name.starts_with('<') && name != "<lt>" && name != "<Space>";
    if special {
        name
    } else {
        "{text}"
    }
}

/// The actions of an Ex command line.
pub fn ex_actions(line: &str) -> Vec<String> {
    let line = line.trim();
    if line.is_empty() {
        return Vec::new();
    }
    if line.parse::<usize>().is_ok() {
        return vec!["ex:{line}".into()];
    }
    for substitute in ["%s/", "s/"] {
        if line.starts_with(substitute) {
            return vec![format!("ex:{substitute}")];
        }
    }
    let (command, arg) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let mut actions = vec![format!("ex:{command}")];
    if command == "set" {
        actions.push(match arg.split_once('=') {
            Some((option, _)) => format!("set:{}=", option.trim()),
            None => format!("set:{arg}"),
        });
    } else if !arg.is_empty() {
        actions.push(format!("ex:{command} {{arg}}"));
    }
    actions
}
