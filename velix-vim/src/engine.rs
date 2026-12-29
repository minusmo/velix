use regex::Regex;
use ropey::RopeSlice;
use smallvec::SmallVec;
use velix_core::{
    movement, search, textobject, Assoc, AstObjectKind, ChangeSet, Direction, Document, Range,
    Selection, TextObjectType, Transaction,
};

use crate::ex::{parse_ex_command, ExCommand};
use crate::key::{keys_to_string, parse_key_sequence, KeyCode, KeyEvent};
use crate::mode::Mode;
use crate::registers::{RegisterContent, Registers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowDir {
    Left,
    Down,
    Up,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorEffect {
    StatusMessage(String),
    OpenFilePicker,
    ToggleFileExplorer,
    OpenFileExplorer { path: Option<String> },
    OpenBufferPicker,
    OpenGrepPicker,
    OpenDiagnosticsPicker,
    OpenSymbolPicker,
    OpenHelp,
    LspHover,
    LspGotoDefinition,
    LspReferences,
    LspRename,
    LspCodeAction,
    LspCompletion,
    LspInfo,
    NextDiagnostic,
    PrevDiagnostic,
    Save { path: Option<String>, quit: bool, force: bool },
    SaveAll { quit: bool, force: bool },
    Quit { force: bool },
    QuitAll { force: bool },
    EditFile(String),
    Reload { force: bool },
    /// Feed these keys back one at a time through `VimEngine::replay_key`.
    PlayMacro { keys: Vec<KeyEvent>, count: usize },
    BufferNext,
    BufferPrev,
    BufferDelete { force: bool },
    SplitVertical,
    SplitHorizontal,
    WindowFocus(WindowDir),
    WindowClose,
    WindowNext,
    ScrollHalfPageDown,
    ScrollHalfPageUp,
    ScrollPageDown,
    ScrollPageUp,
    ScrollLineDown(usize),
    ScrollLineUp(usize),
    CenterView,
    TopView,
    BottomView,
    SetOption { name: String, value: Option<String> },
    SetTheme(String),
    Update { check_only: bool, force: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Delete,
    Change,
    Yank,
    Indent,
    Dedent,
    Lowercase,
    Uppercase,
    ToggleCase,
    /// `r{char}` on a selection.
    Replace(char),
    /// An operator of Vim that Velix does not have yet, by its keys. It takes its motion or ends
    /// the selection, so that the keys after it do not do something else than in Vim.
    Unsupported(&'static str),
}

impl Operator {
    fn symbol(self) -> &'static str {
        match self {
            Operator::Delete => "d",
            Operator::Change => "c",
            Operator::Yank => "y",
            Operator::Indent => ">",
            Operator::Dedent => "<",
            Operator::Lowercase => "gu",
            Operator::Uppercase => "gU",
            Operator::ToggleCase => "g~",
            Operator::Replace(_) => "r",
            Operator::Unsupported(keys) => keys,
        }
    }

    /// The key that applies the operator to whole lines when it is typed after it.
    fn doubled_key(self) -> Option<char> {
        match self {
            Operator::Delete => Some('d'),
            Operator::Change => Some('c'),
            Operator::Yank => Some('y'),
            Operator::Indent => Some('>'),
            Operator::Dedent => Some('<'),
            Operator::Lowercase | Operator::Uppercase | Operator::ToggleCase => None,
            Operator::Replace(_) => None,
            // `zff` goes on to a character, like `dff`.
            Operator::Unsupported("zf") => None,
            Operator::Unsupported(keys) => keys.chars().last(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrefixKey {
    G,
    Space,
    LeftBracket,
    RightBracket,
    Z,
    CtrlW,
    TextObject(TextObjectType),
    Find { dir: Direction, till: bool },
    ReplaceChar,
    SetMark,
    JumpMark { line_start: bool },
    RecordMacro,
    PlayMacro,
}

#[derive(Debug, Default, Clone)]
struct Pending {
    count1: Option<usize>,
    register: Option<char>,
    awaiting_register: bool,
    operator: Option<Operator>,
    count2: Option<usize>,
    prefix: Option<PrefixKey>,
}

impl Pending {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn is_idle(&self) -> bool {
        self.count1.is_none()
            && self.register.is_none()
            && !self.awaiting_register
            && self.operator.is_none()
            && self.count2.is_none()
            && self.prefix.is_none()
    }

    /// The next key belongs to the command being typed, whatever it is.
    fn expects_key(&self) -> bool {
        self.prefix.is_some() || self.awaiting_register || self.operator.is_some()
    }

    fn effective_count(&self) -> usize {
        self.count1.unwrap_or(1) * self.count2.unwrap_or(1)
    }

    fn has_explicit_count(&self) -> bool {
        self.count1.is_some() || self.count2.is_some()
    }

    fn push_digit(&mut self, d: usize) {
        let slot = if self.operator.is_some() {
            &mut self.count2
        } else {
            &mut self.count1
        };
        let next = slot.unwrap_or(0).saturating_mul(10).saturating_add(d);
        *slot = Some(next.min(100_000));
    }

    fn display(&self) -> String {
        let mut s = String::new();
        if self.awaiting_register {
            s.push('"');
        } else if let Some(r) = self.register {
            s.push('"');
            s.push(r);
        }
        if let Some(c) = self.count1 {
            s.push_str(&c.to_string());
        }
        if let Some(op) = self.operator {
            s.push_str(op.symbol());
        }
        if let Some(c) = self.count2 {
            s.push_str(&c.to_string());
        }
        if let Some(p) = self.prefix {
            match p {
                PrefixKey::G => s.push('g'),
                PrefixKey::Space => s.push_str("<Space>"),
                PrefixKey::LeftBracket => s.push('['),
                PrefixKey::RightBracket => s.push(']'),
                PrefixKey::Z => s.push('z'),
                PrefixKey::CtrlW => s.push_str("<C-w>"),
                PrefixKey::TextObject(TextObjectType::Inside) => s.push('i'),
                PrefixKey::TextObject(TextObjectType::Around) => s.push('a'),
                PrefixKey::Find {
                    dir: Direction::Forward,
                    till: false,
                } => s.push('f'),
                PrefixKey::Find {
                    dir: Direction::Backward,
                    till: false,
                } => s.push('F'),
                PrefixKey::Find {
                    dir: Direction::Forward,
                    till: true,
                } => s.push('t'),
                PrefixKey::Find {
                    dir: Direction::Backward,
                    till: true,
                } => s.push('T'),
                PrefixKey::ReplaceChar => s.push('r'),
                PrefixKey::SetMark => s.push('m'),
                PrefixKey::JumpMark { line_start: true } => s.push('\''),
                PrefixKey::JumpMark { line_start: false } => s.push('`'),
                PrefixKey::RecordMacro => s.push('q'),
                PrefixKey::PlayMacro => s.push('@'),
            }
        }
        s
    }
}

/// What `gv` selects.
#[derive(Debug, Clone)]
struct LastVisual {
    mode: Mode,
    ends: Selection,
    /// The column that the primary cursor aimed for.
    goal_col: usize,
}

#[derive(Debug, Clone, Copy)]
struct LastFind {
    ch: char,
    dir: Direction,
    till: bool,
}

#[derive(Debug, Clone)]
enum TextObjectTarget {
    Word { long: bool },
    Paragraph,
    Pair(char, char),
    Quote(char),
    Ast(AstObjectKind),
}

#[derive(Debug, Clone)]
enum MotionSpec {
    Left,
    Right,
    Down,
    Up,
    WordForward { long: bool },
    WordBackward { long: bool },
    WordEnd { long: bool },
    PrevWordEnd { long: bool },
    LineStart,
    FirstNonWhitespace,
    LineEnd,
    DocStart,
    DocEnd { explicit_line: Option<usize> },
    MatchingBracket,
    ParagraphForward,
    ParagraphBackward,
    FindChar { ch: char, dir: Direction, till: bool, repeat: bool },
    AstJump { kind: AstObjectKind, forward: bool },
    Mark { name: char, line_start: bool },
    /// A match of the last search.
    SearchMatch { forward: bool },
}

/// Core Vim modal state machine that executes all edits as Helix-engine `Transaction`s
/// across all active cursors in `Document::selection`.
pub struct VimEngine {
    pub mode: Mode,
    pub registers: Registers,
    pub prompt_buffer: String,
    pub last_search: String,
    pub last_search_forward: bool,
    pub search_highlight_active: bool,
    pub tabstop: usize,
    pending: Pending,
    last_find: Option<LastFind>,
    /// The column each cursor aims for with `j` and `k`, by cursor position. Only valid for
    /// this version of the document.
    goal_cols: (i32, Vec<(usize, usize)>),
    /// What the lines or the block selected in `doc.selection` were made from: ranges from
    /// the anchor to the cursor, which whole lines and rows of a block do not tell. Out of
    /// date if `doc.selection` is no longer the second selection.
    visual_shape: Option<(Selection, Selection)>,
    /// The version of the document that `A` on a block filled shorter lines up in, until
    /// something else changes.
    block_filled: Option<i32>,
    /// Mode to go back to when a search or regex prompt closes.
    prompt_return: Mode,
    /// Keys typed so far for the Normal-mode command in progress (counts, registers,
    /// operator, motion), so dot-repeat replays exactly what the user entered.
    command_keys: Vec<KeyEvent>,
    /// Dot-repeat (`.`) recording of the last repeatable keystroke sequence.
    recording_repeat: Vec<KeyEvent>,
    is_recording: bool,
    last_repeat: Vec<KeyEvent>,
    replaying_repeat: bool,
    /// Last visual selection for `gv`
    last_visual: Option<LastVisual>,
    /// Register and keys of the macro being recorded.
    recording_macro: Option<(char, Vec<KeyEvent>)>,
    /// The key being handled comes from a macro.
    replaying_macro: bool,
    last_macro: Option<char>,
    failed: bool,
}

impl Default for VimEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl VimEngine {
    pub fn new() -> Self {
        Self {
            mode: Mode::Normal,
            registers: Registers::new(),
            prompt_buffer: String::new(),
            last_search: String::new(),
            last_search_forward: true,
            search_highlight_active: false,
            tabstop: 4,
            pending: Pending::default(),
            last_find: None,
            goal_cols: (0, Vec::new()),
            visual_shape: None,
            block_filled: None,
            prompt_return: Mode::Normal,
            command_keys: Vec::new(),
            recording_repeat: Vec::new(),
            is_recording: false,
            last_repeat: Vec::new(),
            replaying_repeat: false,
            last_visual: None,
            recording_macro: None,
            replaying_macro: false,
            last_macro: None,
            failed: false,
        }
    }

    /// The selection from the anchor to the cursor of each range, not yet widened to whole
    /// lines or a block.
    fn visual_ends(&self, doc: &Document) -> Selection {
        match &self.visual_shape {
            Some((ends, shown)) if *shown == doc.selection => ends.clone(),
            _ => doc.selection.clone(),
        }
    }

    /// Select what `ends` covers in the current Visual mode.
    fn select_visual(&mut self, doc: &mut Document, ends: Selection) {
        let slice = doc.text.slice(..);
        let (ends, shown) = match self.mode {
            Mode::VisualLine => {
                let lines = whole_lines(slice, &ends);
                (ends, lines)
            }
            Mode::VisualBlock => {
                let ends = ends.into_single();
                let rows = self.block(doc, ends.primary()).rows(slice);
                (ends, rows)
            }
            _ => {
                let text = ends.clone().transform(|r| selected_text(slice, r));
                (ends, text)
            }
        };
        doc.selection = shown.clone();
        self.visual_shape = Some((ends, shown));
    }

    /// Keep the current selection for `gv`.
    fn remember_visual(&mut self, doc: &Document) {
        let ends = self.visual_ends(doc);
        let cursor = ends.primary().cursor(doc.text.slice(..));
        let goal_col = self.goal_col(doc, cursor);
        let ends = ends.clamp(doc.text.len_chars());
        self.last_visual = Some(LastVisual { mode: self.mode, ends, goal_col });
    }

    /// The block with opposite corners at both ends of `r`. After `$` it goes on to the end of
    /// every line.
    fn block(&self, doc: &Document, r: Range) -> Block {
        let slice = doc.text.slice(..);
        let last_pos = slice.len_chars().saturating_sub(1);
        let line_and_col = |pos: usize| {
            let line = slice.char_to_line(pos.min(last_pos));
            (line, pos.saturating_sub(slice.line_to_char(line)))
        };
        let (anchor_line, anchor_col) = line_and_col(anchor_char(r));
        let cursor = r.cursor(slice);
        let (cursor_line, _) = line_and_col(cursor);
        // A line that is too short for `j` and `k` to keep their column ends before the cursor.
        let goal_col = self.goal_col(doc, cursor);
        let cursor_col = goal_col.min(movement::line_len_no_newline(slice, cursor_line));
        let to_line_ends = goal_col == usize::MAX;
        Block {
            anchor_line,
            cursor_line,
            cursor_col,
            left: anchor_col.min(cursor_col),
            end: (!to_line_ends).then_some(anchor_col.max(cursor_col) + 1),
            backward: !to_line_ends && cursor_col < anchor_col,
        }
    }

    /// Put a cursor after the block on each of its lines, filling shorter ones with spaces.
    fn append_to_block(&mut self, doc: &mut Document) {
        let shape = self.visual_shape.take().filter(|(_, shown)| *shown == doc.selection);
        self.mode = Mode::Insert;
        self.forget_repeat();
        doc.begin_undo_group();
        let Some((ends, _)) = shape else {
            doc.selection = doc.selection.clone().transform(|r| Range::point(r.to()));
            return;
        };

        let block = self.block(doc, ends.primary());
        let slice = doc.text.slice(..);
        let mut fill = Vec::new();
        let cursors = block
            .lines()
            .map(|line| {
                let len = movement::line_len_no_newline(slice, line);
                let end = block.end.unwrap_or(len);
                let pos = slice.line_to_char(line) + end.min(len);
                if end > len {
                    fill.push((pos, pos, Some(" ".repeat(end - len))));
                }
                Range::point(pos)
            })
            .collect();
        doc.selection = Selection::new(cursors, block.cursor_line - block.lines().start());
        if !fill.is_empty() {
            let tx = Transaction::change(&doc.text, fill);
            let filled = |r: Range| Range::point(tx.changes.map_pos(r.head, Assoc::After));
            let cursors = doc.selection.clone().transform(filled);
            doc.commit(tx.with_selection(cursors));
            self.block_filled = Some(doc.version);
        }
    }

    /// `v`, `V` and `<C-v>`: start selecting, change the kind of selection, or end it.
    fn toggle_visual(&mut self, doc: &mut Document, mode: Mode) {
        self.pending.clear();
        if self.mode == mode {
            self.leave_visual(doc);
            return;
        }
        let ends = if self.mode.is_visual() {
            self.visual_ends(doc)
        } else {
            let slice = doc.text.slice(..);
            doc.selection.clone().transform(|r| {
                let pos = r.cursor(slice);
                inclusive_range(pos, pos)
            })
        };
        self.mode = mode;
        self.select_visual(doc, ends);
    }

    /// End Visual mode. A block leaves a cursor on each of its lines.
    pub fn leave_visual(&mut self, doc: &mut Document) {
        if !self.mode.is_visual() {
            return;
        }
        let ends = self.visual_ends(doc);
        let cursors = if self.mode == Mode::VisualBlock {
            let rows = rows_with_text(doc);
            let primary = doc.selection.primary();
            if rows.iter().any(|r| *r == primary) { rows } else { rows.push(primary) }
        } else {
            ends.clone()
        };
        self.remember_visual(doc);
        self.mode = Mode::Normal;
        self.visual_shape = None;
        let slice = doc.text.slice(..);
        doc.selection = cursors
            .transform(|r| Range::point(movement::clamp_normal_pos(slice, r.cursor(slice))));
    }

    /// The cursors to show. A line selection says nothing about their columns, and a cursor can
    /// be on the last line break, which is never selected.
    pub fn cursors(&self, doc: &Document) -> Selection {
        if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
            self.visual_ends(doc)
        } else {
            doc.selection.clone()
        }
    }

    /// Where the primary cursor is.
    pub fn cursor(&self, doc: &Document) -> usize {
        self.visual_ends(doc).primary().cursor(doc.text.slice(..))
    }

    /// Move every cursor, extending the selections in the Visual modes.
    pub fn move_cursors(&mut self, doc: &mut Document, mut target: impl FnMut(usize) -> usize) {
        let slice = doc.text.slice(..);
        let extend = self.mode.is_visual();
        let ends = self.visual_ends(doc).transform(|r| {
            let pos = target(r.cursor(slice));
            if extend {
                inclusive_range(anchor_char(r), pos)
            } else {
                Range::point(movement::clamp_normal_pos(slice, pos))
            }
        });
        if extend {
            self.select_visual(doc, ends);
        } else {
            doc.selection = ends;
        }
    }

    /// Go to `pos` with a single cursor, extending the primary selection in the Visual modes.
    pub fn jump_to(&mut self, doc: &mut Document, pos: usize) {
        doc.selection = self.visual_ends(doc).into_single();
        self.move_cursors(doc, |_| pos);
    }

    /// Normal mode with no half-typed command, so the text may change under the user.
    pub fn is_idle(&self) -> bool {
        self.mode == Mode::Normal && self.pending.is_idle()
    }

    pub fn pending_display(&self) -> String {
        self.pending.display()
    }

    /// Returns Helix-style Which-Key popup hints when a prefix or operator is pending.
    pub fn which_key_hints(&self) -> Option<(&'static str, Vec<(&'static str, &'static str)>)> {
        if self.mode != Mode::Normal && !self.mode.is_visual() {
            return None;
        }
        if let Some(prefix) = self.pending.prefix {
            return match prefix {
                PrefixKey::Space => Some((
                    "Space (Helix Leader)",
                    vec![
                        ("e", "Toggle file explorer"),
                        ("E", "Focus file explorer (reveal)"),
                        ("f", "Fuzzy file picker"),
                        ("b", "Buffer picker"),
                        ("/", "Global grep search"),
                        ("s", "Document symbols (Tree-sitter/LSP)"),
                        ("d", "Diagnostics picker"),
                        ("k", "LSP Hover documentation"),
                        ("r", "LSP Rename symbol"),
                        ("a", "LSP Code action"),
                        ("?", "Keybinding help"),
                    ],
                )),
                PrefixKey::G => Some((
                    "Goto / Case (g)",
                    vec![
                        ("g", "Go to first line"),
                        ("d", "LSP Go to definition"),
                        ("r", "LSP Find references"),
                        ("e", "Previous word end"),
                        ("v", "Reselect last Visual"),
                        ("u", "Lowercase operator"),
                        ("U", "Uppercase operator"),
                        ("~", "Toggle case operator"),
                        ("J", "Join lines as they are"),
                    ],
                )),
                PrefixKey::LeftBracket => Some((
                    "Previous ([)",
                    vec![
                        ("f", "Previous function (Tree-sitter)"),
                        ("c", "Previous class/struct (Tree-sitter)"),
                        ("d", "Previous diagnostic (LSP)"),
                    ],
                )),
                PrefixKey::RightBracket => Some((
                    "Next (])",
                    vec![
                        ("f", "Next function (Tree-sitter)"),
                        ("c", "Next class/struct (Tree-sitter)"),
                        ("d", "Next diagnostic (LSP)"),
                    ],
                )),
                PrefixKey::CtrlW => Some((
                    "Window (<C-w>)",
                    vec![
                        ("v", "Vertical split"),
                        ("s", "Horizontal split"),
                        ("h/j/k/l", "Focus split"),
                        ("w", "Cycle split"),
                        ("q", "Close split"),
                    ],
                )),
                PrefixKey::TextObject(t) => Some((
                    if t == TextObjectType::Inside {
                        "Inside Text Object (i)"
                    } else {
                        "Around Text Object (a)"
                    },
                    vec![
                        ("w / W", "Word / WORD"),
                        ("\" / ' / `", "Quotes"),
                        ("( / { / [ / <", "Delimiters"),
                        ("p", "Paragraph"),
                        ("f", "Function (Tree-sitter AST)"),
                        ("c", "Class / Struct (Tree-sitter AST)"),
                        ("a", "Parameter / Arg (Tree-sitter AST)"),
                        ("m", "Comment (Tree-sitter AST)"),
                    ],
                )),
                PrefixKey::Z => Some((
                    "View (z)",
                    vec![
                        ("z", "Center cursor on screen"),
                        ("t", "Cursor to top of screen"),
                        ("b", "Cursor to bottom of screen"),
                    ],
                )),
                _ => None,
            };
        }
        if let Some(op) = self.pending.operator {
            let title = match op {
                Operator::Delete => "Delete Operator (d)",
                Operator::Change => "Change Operator (c)",
                Operator::Yank => "Yank Operator (y)",
                Operator::Indent => "Indent Operator (>)",
                Operator::Dedent => "Dedent Operator (<)",
                _ => "Operator",
            };
            return Some((
                title,
                vec![
                    ("w / e / b / $", "Motion (word / end / back / EOL)"),
                    ("i / a", "Inside / Around text object"),
                    ("d / c / y", "Double key for whole line"),
                    ("f / t", "Find / till character"),
                    ("%", "Matching bracket"),
                ],
            ));
        }
        None
    }

    /// Handle a key typed by the user.
    pub fn handle_key(&mut self, doc: &mut Document, key: KeyEvent) -> Vec<EditorEffect> {
        if let Some((_, keys)) = &mut self.recording_macro {
            let in_command_mode = self.mode == Mode::Normal || self.mode.is_visual();
            if key == KeyEvent::char('q') && in_command_mode && !self.pending.expects_key() {
                self.pending.clear();
                return self.finish_macro_recording();
            }
            // Completions arrive later; `record_replacement` records what was accepted.
            if !(self.mode == Mode::Insert && key == KeyEvent::ctrl(' ')) {
                keys.push(key);
            }
        }
        self.process_key(doc, key)
    }

    fn process_key(&mut self, doc: &mut Document, key: KeyEvent) -> Vec<EditorEffect> {
        self.failed = false;
        let mut effects = Vec::new();
        // The pattern in `d/pattern` belongs to the command too.
        let in_command = self.mode == Mode::Normal || self.pending.operator.is_some();
        if in_command && !self.replaying_repeat {
            if self.pending.is_idle() {
                self.command_keys.clear();
            }
            self.command_keys.push(key);
        }
        match self.mode {
            Mode::Insert => self.handle_insert(doc, key, &mut effects),
            Mode::Replace => self.handle_replace_mode(doc, key, &mut effects),
            Mode::Command => self.handle_command_prompt(doc, key, &mut effects),
            Mode::Search { forward } => self.handle_search_prompt(doc, key, forward, &mut effects),
            Mode::MultiCursorRegex { split } => {
                self.handle_multicursor_prompt(doc, key, split, &mut effects)
            }
            Mode::Normal | Mode::Visual | Mode::VisualLine | Mode::VisualBlock => {
                self.handle_normal_or_visual(doc, key, &mut effects)
            }
        }
        if let Some(e) = self.registers.take_error() {
            effects.push(EditorEffect::StatusMessage(format!("Clipboard: {e}")));
        }
        effects
    }

    /// Handle a key that comes from a macro rather than from the user.
    pub fn replay_key(&mut self, doc: &mut Document, key: KeyEvent) -> Vec<EditorEffect> {
        self.replaying_macro = true;
        let effects = self.process_key(doc, key);
        self.replaying_macro = false;
        effects
    }

    /// Whether the latest key could not do what it asked for. This ends a running macro.
    pub fn take_failed(&mut self) -> bool {
        std::mem::take(&mut self.failed)
    }

    pub fn recording_register(&self) -> Option<char> {
        self.recording_macro.as_ref().map(|(reg, _)| *reg)
    }

    fn finish_macro_recording(&mut self) -> Vec<EditorEffect> {
        let Some((reg, keys)) = self.recording_macro.take() else {
            return Vec::new();
        };
        self.registers.write_macro(reg, &keys_to_string(&keys));
        vec![EditorEffect::StatusMessage(format!("Recorded @{reg}"))]
    }

    fn play_macro(&mut self, name: char, count: usize, effects: &mut Vec<EditorEffect>) {
        let reg = if name == '@' { self.last_macro } else { Some(name) };
        let Some(reg) = reg else {
            self.fail(effects, "No macro was played yet".into());
            return;
        };
        let text = self
            .registers
            .read(Some(reg))
            .map(|c| c.values.join("\n"))
            .unwrap_or_default();
        if text.is_empty() {
            self.fail(effects, format!("Register '{reg}' is empty"));
            return;
        }
        self.last_macro = Some(reg);
        effects.push(EditorEffect::PlayMacro {
            keys: parse_key_sequence(&text),
            count,
        });
    }

    fn fail(&mut self, effects: &mut Vec<EditorEffect>, message: String) {
        self.failed = true;
        effects.push(EditorEffect::StatusMessage(message));
    }

    /// Record an edit the frontend made while typing (an accepted completion) as if the user
    /// had deleted `deleted` characters and typed `inserted`.
    pub fn record_replacement(&mut self, deleted: usize, inserted: &str) {
        let backspace = KeyEvent::special(KeyCode::Backspace);
        let keys = std::iter::repeat_n(backspace, deleted)
            .chain(inserted.chars().map(KeyEvent::char));
        if let Some((_, recorded)) = &mut self.recording_macro {
            recorded.extend(keys.clone());
        }
        if self.is_recording && !self.replaying_repeat {
            self.recording_repeat.extend(keys);
        }
    }

    /// Insert text pasted into the terminal, never running it as commands.
    pub fn handle_paste(&mut self, doc: &mut Document, text: &str) -> Vec<EditorEffect> {
        // Terminals send line breaks as carriage returns.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut effects = Vec::new();
        if text.is_empty() {
            return effects;
        }
        let esc = KeyEvent::special(KeyCode::Esc);
        match self.mode {
            Mode::Insert => self.insert_literal(doc, &text),
            Mode::Replace => {
                for c in text.chars() {
                    effects.extend(self.handle_key(doc, KeyEvent::char(c)));
                }
            }
            Mode::Command | Mode::Search { .. } | Mode::MultiCursorRegex { .. } => {
                for c in text.lines().next().unwrap_or("").chars() {
                    effects.extend(self.handle_key(doc, KeyEvent::char(c)));
                }
            }
            Mode::Normal => {
                if !self.pending.is_idle() {
                    effects.extend(self.handle_key(doc, esc));
                }
                effects.extend(self.handle_key(doc, KeyEvent::char('i')));
                self.insert_literal(doc, &text);
                effects.extend(self.handle_key(doc, esc));
            }
            Mode::Visual | Mode::VisualLine | Mode::VisualBlock => {
                self.pending.clear();
                for c in "\"_c".chars() {
                    effects.extend(self.handle_key(doc, KeyEvent::char(c)));
                }
                self.insert_literal(doc, &text);
                effects.extend(self.handle_key(doc, esc));
            }
        }
        effects
    }

    /// Insert `text` at every cursor without auto-indent. It is recorded as plain characters,
    /// so a repeat inserts exactly the same text.
    fn insert_literal(&mut self, doc: &mut Document, text: &str) {
        doc.commit(Transaction::insert(&doc.text, &doc.selection, text));
        self.record_replacement(0, text);
    }

    fn begin_repeat_recording(&mut self) {
        if !self.replaying_repeat {
            self.recording_repeat.clone_from(&self.command_keys);
            self.is_recording = true;
        }
    }

    /// Visual-mode edits cannot be dot-repeated yet. Drop the previous recording so `.`
    /// does nothing instead of replaying an unrelated older command.
    fn forget_repeat(&mut self) {
        self.is_recording = false;
        self.last_repeat.clear();
    }

    fn finish_repeat_recording(&mut self) {
        if !self.replaying_repeat && self.is_recording {
            self.last_repeat = self.recording_repeat.clone();
            self.is_recording = false;
        }
    }

    fn handle_insert(
        &mut self,
        doc: &mut Document,
        key: KeyEvent,
        effects: &mut Vec<EditorEffect>,
    ) {
        if self.is_recording && !self.replaying_repeat && key != KeyEvent::ctrl(' ') {
            self.recording_repeat.push(key);
        }

        match (key.code, key.ctrl, key.alt) {
            (KeyCode::Esc, _, _) | (KeyCode::Char('c'), true, false) => {
                doc.end_undo_group();
                if self.block_filled.take() == Some(doc.version) {
                    // Nothing was typed after the spaces.
                    doc.undo();
                }
                self.mode = Mode::Normal;
                // Vim convention: leaving insert mode steps cursor 1 char left on same line if not at line start
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let pos = r.head.min(slice.len_chars());
                    let line_start = movement::move_line_start(slice, pos);
                    let new_pos = if pos > line_start { pos - 1 } else { pos };
                    Range::point(movement::clamp_normal_pos(slice, new_pos))
                });
                self.finish_repeat_recording();
            }
            (KeyCode::Char(' '), true, false) => {
                effects.push(EditorEffect::LspCompletion);
            }
            (KeyCode::Enter, _, _) => {
                // Auto-indent matching current line's leading whitespace!
                let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                    let slice = doc.text.slice(..);
                    let pos = r.head.min(slice.len_chars());
                    let line_idx = slice.char_to_line(pos);
                    let line_start = slice.line_to_char(line_idx);
                    let mut indent = String::new();
                    for idx in line_start..pos {
                        let c = slice.char(idx);
                        if c == ' ' || c == '\t' {
                            indent.push(c);
                        } else {
                            break;
                        }
                    }
                    // Extra indent after `{`, `(`, `[`, `:`
                    if pos > line_start {
                        let prev = slice.char(pos - 1);
                        if matches!(prev, '{' | '(' | '[' | ':') {
                            indent.push_str(&" ".repeat(self.tabstop));
                        }
                    }
                    (pos, pos, Some(format!("\n{indent}")))
                });
                let new_sel = doc.selection.map(&tx.changes);
                doc.commit(tx.with_selection(new_sel));
            }
            (KeyCode::Tab, _, _) => {
                let spaces = " ".repeat(self.tabstop);
                let tx = Transaction::insert(&doc.text, &doc.selection, &spaces);
                doc.commit(tx);
            }
            (KeyCode::Backspace, _, _) | (KeyCode::Char('h'), true, false) => {
                let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                    let pos = r.head.min(doc.text.len_chars());
                    if pos > 0 {
                        (pos - 1, pos, None)
                    } else {
                        (pos, pos, None)
                    }
                });
                let new_sel = doc.selection.map(&tx.changes);
                doc.commit(tx.with_selection(new_sel));
            }
            (KeyCode::Delete, _, _) => {
                let len = doc.text.len_chars();
                let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                    let pos = r.head.min(len);
                    if pos < len {
                        (pos, pos + 1, None)
                    } else {
                        (pos, pos, None)
                    }
                });
                let new_sel = doc.selection.map(&tx.changes);
                doc.commit(tx.with_selection(new_sel));
            }
            (KeyCode::Char('w'), true, false) => {
                // Ctrl-w in Insert mode deletes previous word
                let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                    let pos = r.head.min(doc.text.len_chars());
                    let slice = doc.text.slice(..);
                    let line_start = slice.line_to_char(slice.char_to_line(pos));
                    let prev = if pos == line_start {
                        pos.saturating_sub(1)
                    } else {
                        movement::move_prev_word_start(slice, pos, false, 1).max(line_start)
                    };
                    (prev, pos, None)
                });
                let new_sel = doc.selection.map(&tx.changes);
                doc.commit(tx.with_selection(new_sel));
            }
            (KeyCode::Left, _, _) => {
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    Range::point(movement::move_horizontally(
                        slice,
                        r.head,
                        Direction::Backward,
                        1,
                        true,
                    ))
                });
            }
            (KeyCode::Right, _, _) => {
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    Range::point(movement::move_horizontally(
                        slice,
                        r.head,
                        Direction::Forward,
                        1,
                        true,
                    ))
                });
            }
            (KeyCode::Up, _, _) => {
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let (p, _) =
                        movement::move_vertically(slice, r.head, Direction::Backward, 1, None, true);
                    Range::point(p)
                });
            }
            (KeyCode::Down, _, _) => {
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let (p, _) =
                        movement::move_vertically(slice, r.head, Direction::Forward, 1, None, true);
                    Range::point(p)
                });
            }
            (KeyCode::Char(c), false, false) => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                let tx = Transaction::insert(&doc.text, &doc.selection, s);
                doc.commit(tx);
            }
            _ => {}
        }
    }

    fn handle_replace_mode(&mut self, doc: &mut Document, key: KeyEvent, _effects: &mut Vec<EditorEffect>) {
        if self.is_recording && !self.replaying_repeat {
            self.recording_repeat.push(key);
        }
        match key.code {
            KeyCode::Esc => {
                doc.end_undo_group();
                self.mode = Mode::Normal;
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let line_start = movement::move_line_start(slice, r.head);
                    Range::point(r.head.saturating_sub(1).max(line_start))
                });
                self.finish_repeat_recording();
            }
            KeyCode::Char(c) if !key.ctrl && !key.alt => {
                let len = doc.text.len_chars();
                let s = c.to_string();
                let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                    let pos = r.head.min(len);
                    let end = if pos < len && doc.text.char(pos) != '\n' {
                        pos + 1
                    } else {
                        pos
                    };
                    (pos, end, Some(s.clone()))
                });
                // Step every cursor past the character it just wrote.
                let new_sel = doc.selection.clone().transform(|r| {
                    let start = tx.changes.map_pos(r.head.min(len), Assoc::Before);
                    Range::point(start + 1)
                });
                doc.commit(tx.with_selection(new_sel));
            }
            _ => {}
        }
    }

    fn handle_command_prompt(
        &mut self,
        doc: &mut Document,
        key: KeyEvent,
        effects: &mut Vec<EditorEffect>,
    ) {
        match key.code {
            KeyCode::Esc => {
                self.prompt_buffer.clear();
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                if self.prompt_buffer.pop().is_none() {
                    self.mode = Mode::Normal;
                }
            }
            KeyCode::Enter => {
                let cmd_str = std::mem::take(&mut self.prompt_buffer);
                self.mode = Mode::Normal;
                self.execute_ex_command(doc, &cmd_str, effects);
            }
            KeyCode::Char(c) if !key.ctrl && !key.alt => {
                self.prompt_buffer.push(c);
            }
            _ => {}
        }
    }

    fn handle_search_prompt(
        &mut self,
        doc: &mut Document,
        key: KeyEvent,
        forward: bool,
        effects: &mut Vec<EditorEffect>,
    ) {
        match key.code {
            KeyCode::Esc => {
                self.prompt_buffer.clear();
                self.pending.clear();
                self.mode = self.prompt_return;
            }
            KeyCode::Backspace => {
                if self.prompt_buffer.pop().is_none() {
                    self.pending.clear();
                    self.mode = self.prompt_return;
                }
            }
            KeyCode::Enter => {
                let pattern = std::mem::take(&mut self.prompt_buffer);
                self.mode = self.prompt_return;
                if pattern.is_empty() {
                    self.pending.clear();
                } else {
                    self.last_search = pattern;
                    self.last_search_forward = forward;
                    self.search_highlight_active = true;
                    self.search_motion(doc, forward, effects);
                }
            }
            KeyCode::Char(c) if !key.ctrl && !key.alt => {
                self.prompt_buffer.push(c);
            }
            _ => {}
        }
    }

    fn handle_multicursor_prompt(
        &mut self,
        doc: &mut Document,
        key: KeyEvent,
        split: bool,
        effects: &mut Vec<EditorEffect>,
    ) {
        match key.code {
            KeyCode::Esc => {
                self.prompt_buffer.clear();
                self.mode = self.prompt_return;
            }
            KeyCode::Backspace => {
                if self.prompt_buffer.pop().is_none() {
                    self.mode = self.prompt_return;
                }
            }
            KeyCode::Enter => {
                let pattern = std::mem::take(&mut self.prompt_buffer);
                let result = if split {
                    search::split_selection_on_regex(doc.text.slice(..), &doc.selection, &pattern)
                } else {
                    search::select_regex_in_selection(doc.text.slice(..), &doc.selection, &pattern)
                };
                match result {
                    Ok(Some(new_sel)) => {
                        let count = new_sel.len();
                        doc.selection = new_sel;
                        self.mode = Mode::Visual;
                        effects.push(EditorEffect::StatusMessage(format!(
                            "Helix engine: {count} selection(s) active"
                        )));
                    }
                    Ok(None) => {
                        self.mode = self.prompt_return;
                        self.fail(
                            effects,
                            format!("No matches for /{pattern}/ inside selection"),
                        );
                    }
                    Err(e) => {
                        self.mode = self.prompt_return;
                        self.fail(effects, format!("Invalid regex: {e}"));
                    }
                }
            }
            KeyCode::Char(c) if !key.ctrl && !key.alt => {
                self.prompt_buffer.push(c);
            }
            _ => {}
        }
    }

    fn execute_ex_command(
        &mut self,
        doc: &mut Document,
        input: &str,
        effects: &mut Vec<EditorEffect>,
    ) {
        match parse_ex_command(input) {
            ExCommand::Write { path, force } => {
                effects.push(EditorEffect::Save { path, quit: false, force })
            }
            ExCommand::WriteAll { force } => {
                effects.push(EditorEffect::SaveAll { quit: false, force })
            }
            ExCommand::Quit { force } => effects.push(EditorEffect::Quit { force }),
            ExCommand::QuitAll { force } => effects.push(EditorEffect::QuitAll { force }),
            ExCommand::WriteQuit { path, force } => {
                effects.push(EditorEffect::Save { path, quit: true, force })
            }
            ExCommand::WriteQuitAll { force } => {
                effects.push(EditorEffect::SaveAll { quit: true, force })
            }
            ExCommand::Edit { path } => effects.push(EditorEffect::EditFile(path)),
            ExCommand::Reload { force } => effects.push(EditorEffect::Reload { force }),
            ExCommand::BufferNext => effects.push(EditorEffect::BufferNext),
            ExCommand::BufferPrev => effects.push(EditorEffect::BufferPrev),
            ExCommand::BufferDelete { force } => {
                effects.push(EditorEffect::BufferDelete { force })
            }
            ExCommand::BufferList => effects.push(EditorEffect::OpenBufferPicker),
            ExCommand::GotoLine(line) => {
                let pos = movement::move_to_line(doc.text.slice(..), line);
                doc.selection = Selection::point(pos);
            }
            ExCommand::Substitute {
                all_lines,
                pattern,
                replacement,
                global,
            } => {
                self.execute_substitute(doc, all_lines, &pattern, &replacement, global, effects);
            }
            ExCommand::SetOption { name, value } => {
                if name == "tabstop" || name == "ts" {
                    if let Some(Ok(n)) = value.as_ref().map(|v| v.parse::<usize>()) {
                        self.tabstop = n.clamp(1, 16);
                    }
                }
                if name == "clipboard" {
                    match value.as_deref() {
                        Some("unnamedplus" | "unnamed") => self.registers.unnamed_clipboard = true,
                        Some("" | "none") => self.registers.unnamed_clipboard = false,
                        _ => {}
                    }
                }
                effects.push(EditorEffect::SetOption { name, value });
            }
            ExCommand::Theme(name) => effects.push(EditorEffect::SetTheme(name)),
            ExCommand::Explore { path } => effects.push(EditorEffect::OpenFileExplorer { path }),
            ExCommand::Update { check_only, force } => {
                effects.push(EditorEffect::Update { check_only, force });
            }
            ExCommand::LspInfo => effects.push(EditorEffect::LspInfo),
            ExCommand::Help => effects.push(EditorEffect::OpenHelp),
            ExCommand::Unknown(msg) => {
                if !msg.is_empty() {
                    self.fail(effects, msg);
                }
            }
        }
    }

    fn execute_substitute(
        &mut self,
        doc: &mut Document,
        all_lines: bool,
        pattern: &str,
        replacement: &str,
        global: bool,
        effects: &mut Vec<EditorEffect>,
    ) {
        let re = match Regex::new(pattern) {
            Ok(r) => r,
            Err(e) => {
                self.fail(effects, format!("Invalid regex: {e}"));
                return;
            }
        };

        let slice = doc.text.slice(..);
        let line_range = if all_lines {
            0..movement::effective_line_count(slice)
        } else {
            let last = slice.len_chars().saturating_sub(1);
            let cur = slice.char_to_line(self.cursor(doc).min(last));
            cur..(cur + 1)
        };

        let template = vim_replacement_template(replacement);
        let mut edits = Vec::new();
        let mut count = 0usize;
        for line_idx in line_range {
            let start_char = slice.line_to_char(line_idx);
            let len = movement::line_len_no_newline(slice, line_idx);
            let line_text = slice.slice(start_char..start_char + len).to_string();
            let base_byte = slice.char_to_byte(start_char);

            for caps in re.captures_iter(&line_text) {
                let Some(m) = caps.get(0) else { continue };
                let ms = slice.byte_to_char(base_byte + m.start());
                let me = slice.byte_to_char(base_byte + m.end());
                let mut rep = String::new();
                caps.expand(&template, &mut rep);
                edits.push((ms, me, Some(rep)));
                count += 1;
                if !global {
                    break;
                }
            }
        }

        if edits.is_empty() {
            self.fail(effects, format!("Pattern not found: {pattern}"));
        } else {
            let tx = Transaction::change(&doc.text, edits);
            doc.commit(tx);
            effects.push(EditorEffect::StatusMessage(format!(
                "{count} substitution(s) applied"
            )));
        }
    }

    fn continues_operator(&self, key: KeyEvent) -> bool {
        let KeyCode::Char(c) = key.code else {
            return !matches!(key.code, KeyCode::PageUp | KeyCode::PageDown);
        };
        let doubled = self.pending.operator.and_then(Operator::doubled_key) == Some(c);
        let plain = !key.ctrl && !key.alt;
        plain && (doubled || c.is_ascii_digit() || "iahjklwWbBeEgG^$%{}fFtT;,[]'`/?nN".contains(c))
    }

    fn open_prompt(&mut self, prompt: Mode) {
        // An operator waits for the match that the search finds.
        if self.pending.operator.is_none() {
            self.pending.clear();
        }
        self.prompt_buffer.clear();
        self.prompt_return = self.mode;
        self.mode = prompt;
    }

    /// Go to the next match of the last search, or apply the pending operator up to it.
    fn search_motion(&mut self, doc: &mut Document, forward: bool, effects: &mut Vec<EditorEffect>) {
        let from = self.cursor(doc);
        if self.last_search.is_empty() {
            self.pending.clear();
            self.failed = true;
        } else if self.pending.operator.is_none() {
            self.pending.clear();
            self.jump_search_match(doc, from, forward, effects);
        } else if let Err(message) = self.find_match(doc, from, forward) {
            self.pending.clear();
            self.fail(effects, message);
        } else {
            self.dispatch_motion(doc, MotionSpec::SearchMatch { forward }, effects);
        }
    }

    fn jump_search_match(
        &mut self,
        doc: &mut Document,
        from: usize,
        forward: bool,
        effects: &mut Vec<EditorEffect>,
    ) {
        match self.find_match(doc, from, forward) {
            Ok(start) => self.jump_to(doc, start),
            Err(message) => self.fail(effects, message),
        }
    }

    /// Where the next match of the last search starts, or why there is none. Searches wrap
    /// around, so a pattern that matches anywhere is found from everywhere.
    fn find_match(&self, doc: &Document, from: usize, forward: bool) -> Result<usize, String> {
        let dir = if forward {
            Direction::Forward
        } else {
            Direction::Backward
        };
        match search::find_regex_match(doc.text.slice(..), &self.last_search, from, dir) {
            Ok(Some((start, _end))) => Ok(start),
            Ok(None) => Err(format!("Pattern not found: {}", self.last_search)),
            Err(e) => Err(format!("Invalid regex: {e}")),
        }
    }

    fn handle_normal_or_visual(
        &mut self,
        doc: &mut Document,
        key: KeyEvent,
        effects: &mut Vec<EditorEffect>,
    ) {
        // Esc always cancels pending state / visual mode / search highlight
        if key.code == KeyCode::Esc {
            self.pending.clear();
            if self.mode.is_visual() {
                self.leave_visual(doc);
            } else if doc.selection.len() > 1 {
                doc.selection = doc.selection.clone().into_single();
            } else {
                self.search_highlight_active = false;
            }
            return;
        }

        // Handle awaiting register name `"x`
        if self.pending.awaiting_register {
            self.pending.awaiting_register = false;
            if let KeyCode::Char(c) = key.code {
                self.pending.register = Some(c);
            }
            return;
        }

        // Handle active prefix keys (`g`, `<Space>`, `[`, `]`, `z`, `<C-w>`, `i`/`a` text obj, `f`/`t`, `r`, `m`, `'`)
        if let Some(prefix) = self.pending.prefix {
            self.handle_prefix(doc, prefix, key, effects);
            return;
        }

        // After an operator, anything but a motion or a text object gives up on it.
        if self.pending.operator.is_some() && !self.continues_operator(key) {
            self.pending.clear();
            self.failed = true;
            return;
        }

        // Control & Alt Helix-powered shortcuts (available in Normal and Visual)
        if key.ctrl && !key.alt {
            match key.code {
                KeyCode::Char('r') if self.mode.is_visual() => {
                    self.pending.clear();
                    self.failed = true;
                    return;
                }
                KeyCode::Char('r') => {
                    self.pending.clear();
                    if doc.redo() {
                        leave_selection(doc);
                        effects.push(EditorEffect::StatusMessage("Redo".into()));
                    } else {
                        effects.push(EditorEffect::StatusMessage("Already at newest change".into()));
                    }
                    return;
                }
                KeyCode::Char('n') => {
                    // Helix/VSCode native multi-cursor: add next occurrence!
                    self.pending.clear();
                    doc.selection = search::add_next_occurrence(doc.text.slice(..), &doc.selection);
                    self.mode = Mode::Visual;
                    effects.push(EditorEffect::StatusMessage(format!(
                        "{} cursor(s)",
                        doc.selection.len()
                    )));
                    return;
                }
                KeyCode::Char('v') => {
                    // Visual Block mode (Helix multi-cursor rectangle!)
                    self.toggle_visual(doc, Mode::VisualBlock);
                    return;
                }
                KeyCode::Char('w') => {
                    self.pending.prefix = Some(PrefixKey::CtrlW);
                    return;
                }
                KeyCode::Char('d') => {
                    self.pending.clear();
                    effects.push(EditorEffect::ScrollHalfPageDown);
                    return;
                }
                KeyCode::Char('u') => {
                    self.pending.clear();
                    effects.push(EditorEffect::ScrollHalfPageUp);
                    return;
                }
                KeyCode::Char('f') => {
                    self.pending.clear();
                    effects.push(EditorEffect::ScrollPageDown);
                    return;
                }
                KeyCode::Char('b') => {
                    self.pending.clear();
                    effects.push(EditorEffect::ScrollPageUp);
                    return;
                }
                KeyCode::Char('e') => {
                    let count = self.pending.effective_count();
                    self.pending.clear();
                    effects.push(EditorEffect::ScrollLineDown(count));
                    return;
                }
                KeyCode::Char('y') => {
                    let count = self.pending.effective_count();
                    self.pending.clear();
                    effects.push(EditorEffect::ScrollLineUp(count));
                    return;
                }
                _ => return,
            }
        }

        if key.alt && !key.ctrl {
            match key.code {
                KeyCode::Char('j') => {
                    // Add cursor on line below (Helix C!)
                    self.add_cursor_vertical(doc, Direction::Forward);
                    effects.push(EditorEffect::StatusMessage(format!(
                        "{} cursor(s)",
                        doc.selection.len()
                    )));
                    return;
                }
                KeyCode::Char('k') => {
                    // Add cursor on line above (Helix Alt-C!)
                    self.add_cursor_vertical(doc, Direction::Backward);
                    effects.push(EditorEffect::StatusMessage(format!(
                        "{} cursor(s)",
                        doc.selection.len()
                    )));
                    return;
                }
                KeyCode::Char('o') => {
                    // Helix Tree-sitter AST expand selection!
                    if let Some(syntax) = &doc.syntax {
                        let new_sel = doc.selection.clone().transform(|r| {
                            if let Some((a, b)) = syntax.expand_selection(&doc.text, r.from(), r.to()) {
                                Range::new(a, b)
                            } else {
                                r
                            }
                        });
                        doc.selection = new_sel;
                        self.mode = Mode::Visual;
                    }
                    return;
                }
                KeyCode::Char('i') => {
                    // Helix Tree-sitter AST shrink selection!
                    if let Some(syntax) = &doc.syntax {
                        let new_sel = doc.selection.clone().transform(|r| {
                            if let Some((a, b)) = syntax.shrink_selection(&doc.text, r.from(), r.to()) {
                                Range::new(a, b)
                            } else {
                                r
                            }
                        });
                        doc.selection = new_sel;
                    }
                    return;
                }
                KeyCode::Char(',') => {
                    // Helix `,`: collapse to primary cursor
                    doc.selection = doc.selection.clone().into_single();
                    return;
                }
                _ => return,
            }
        }

        let KeyCode::Char(c) = key.code else {
            // Arrow keys & navigation keys in Normal/Visual
            match key.code {
                KeyCode::Left => self.dispatch_motion(doc, MotionSpec::Left, effects),
                KeyCode::Right => self.dispatch_motion(doc, MotionSpec::Right, effects),
                KeyCode::Down => self.dispatch_motion(doc, MotionSpec::Down, effects),
                KeyCode::Up => self.dispatch_motion(doc, MotionSpec::Up, effects),
                KeyCode::Home => self.dispatch_motion(doc, MotionSpec::LineStart, effects),
                KeyCode::End => self.dispatch_motion(doc, MotionSpec::LineEnd, effects),
                KeyCode::PageDown => effects.push(EditorEffect::ScrollPageDown),
                KeyCode::PageUp => effects.push(EditorEffect::ScrollPageUp),
                _ => {}
            }
            return;
        };

        // Digits build counts (except '0' when no count is active -> LineStart motion!)
        if c.is_ascii_digit() {
            let d = (c as u8 - b'0') as usize;
            let in_count = if self.pending.operator.is_some() {
                self.pending.count2.is_some()
            } else {
                self.pending.count1.is_some()
            };
            if d > 0 || in_count {
                self.pending.push_digit(d);
                return;
            }
        }

        // Visual-mode specific operators & Helix multi-cursor regex commands
        if self.mode.is_visual() {
            match c {
                'd' | 'x' => {
                    self.apply_operator_visual(doc, Operator::Delete, effects);
                    return;
                }
                'c' => {
                    self.apply_operator_visual(doc, Operator::Change, effects);
                    return;
                }
                'y' => {
                    self.apply_operator_visual(doc, Operator::Yank, effects);
                    return;
                }
                'Y' => {
                    let ends = self.visual_ends(doc);
                    self.mode = Mode::VisualLine;
                    self.select_visual(doc, ends);
                    self.apply_operator_visual(doc, Operator::Yank, effects);
                    return;
                }
                '>' => {
                    self.apply_operator_visual(doc, Operator::Indent, effects);
                    return;
                }
                '<' => {
                    self.apply_operator_visual(doc, Operator::Dedent, effects);
                    return;
                }
                '~' => {
                    self.apply_operator_visual(doc, Operator::ToggleCase, effects);
                    return;
                }
                'u' => {
                    self.apply_operator_visual(doc, Operator::Lowercase, effects);
                    return;
                }
                'U' => {
                    self.apply_operator_visual(doc, Operator::Uppercase, effects);
                    return;
                }
                'J' => {
                    self.join(doc, false);
                    return;
                }
                'I' if self.mode == Mode::VisualBlock => {
                    // Insert at start of every block cursor!
                    self.mode = Mode::Insert;
                    self.visual_shape = None;
                    doc.selection = doc.selection.clone().transform(|r| Range::point(r.from()));
                    self.forget_repeat();
                    doc.begin_undo_group();
                    return;
                }
                'A' if self.mode == Mode::VisualBlock => {
                    self.append_to_block(doc);
                    return;
                }
                's' => {
                    // Helix iconic `s`: select all regex matches inside selection!
                    self.open_prompt(Mode::MultiCursorRegex { split: false });
                    return;
                }
                'S' => {
                    // Helix iconic `S`: split selection on regex!
                    self.open_prompt(Mode::MultiCursorRegex { split: true });
                    return;
                }
                'o' => {
                    // Flip anchor/head of selection
                    let slice = doc.text.slice(..);
                    let ends = self.visual_ends(doc);
                    let ends = if self.mode == Mode::VisualBlock {
                        let block = self.block(doc, ends.primary());
                        let corner = slice.line_to_char(block.cursor_line) + block.cursor_col;
                        ends.transform(|r| inclusive_range(corner, anchor_char(r)))
                    } else {
                        ends.transform(|r| r.flip())
                    };
                    // `j` and `k` go on from the column that the cursor is in now.
                    self.goal_cols.1.clear();
                    self.select_visual(doc, ends);
                    return;
                }
                'i' => {
                    self.pending.prefix = Some(PrefixKey::TextObject(TextObjectType::Inside));
                    return;
                }
                'a' => {
                    self.pending.prefix = Some(PrefixKey::TextObject(TextObjectType::Around));
                    return;
                }
                'p' | 'P' => {
                    // Replace visual selection with register
                    self.paste_over_visual(doc, effects);
                    return;
                }
                // These edit from the cursor on in Normal mode, which would ignore the
                // selection.
                'A' | 'C' | 'D' | 'I' | 'O' | 'R' | 'X' | '.' => {
                    self.pending.clear();
                    self.failed = true;
                    return;
                }
                _ => {}
            }
        }

        // Operator-pending doubled keys (`dd`, `cc`, `yy`, `>>`, `<<`) & `i`/`a` text objects
        if let Some(op) = self.pending.operator {
            if op.doubled_key() == Some(c) {
                self.apply_linewise_operator(doc, op, effects);
                return;
            }
            let object = match c {
                'i' => Some(TextObjectType::Inside),
                'a' => Some(TextObjectType::Around),
                _ => None,
            };
            if let Some(object) = object {
                self.pending.prefix = Some(PrefixKey::TextObject(object));
                return;
            }
        }

        // Main Normal (and shared Visual motion) dispatch
        match c {
            // Register prefix
            '"' => {
                self.pending.awaiting_register = true;
            }
            // Prefixes
            ' ' if self.pending.operator.is_none() => {
                self.pending.prefix = Some(PrefixKey::Space);
            }
            'g' => {
                self.pending.prefix = Some(PrefixKey::G);
            }
            '[' => {
                self.pending.prefix = Some(PrefixKey::LeftBracket);
            }
            ']' => {
                self.pending.prefix = Some(PrefixKey::RightBracket);
            }
            'z' if self.pending.operator.is_none() => {
                self.pending.prefix = Some(PrefixKey::Z);
            }
            'm' if self.pending.operator.is_none() => {
                self.pending.prefix = Some(PrefixKey::SetMark);
            }
            '\'' => {
                self.pending.prefix = Some(PrefixKey::JumpMark { line_start: true });
            }
            '`' => {
                self.pending.prefix = Some(PrefixKey::JumpMark { line_start: false });
            }
            'f' => {
                self.pending.prefix = Some(PrefixKey::Find {
                    dir: Direction::Forward,
                    till: false,
                });
            }
            'F' => {
                self.pending.prefix = Some(PrefixKey::Find {
                    dir: Direction::Backward,
                    till: false,
                });
            }
            't' => {
                self.pending.prefix = Some(PrefixKey::Find {
                    dir: Direction::Forward,
                    till: true,
                });
            }
            'T' => {
                self.pending.prefix = Some(PrefixKey::Find {
                    dir: Direction::Backward,
                    till: true,
                });
            }
            ';' => {
                if let Some(lf) = self.last_find {
                    self.dispatch_motion(
                        doc,
                        MotionSpec::FindChar {
                            ch: lf.ch,
                            dir: lf.dir,
                            till: lf.till,
                            repeat: true,
                        },
                        effects,
                    );
                } else {
                    self.failed = true;
                }
            }
            ',' => {
                if self.pending.operator.is_none() && doc.selection.len() > 1 && self.last_find.is_none() {
                    // Helix convenience: collapse multi-cursors when no find motion is active
                    doc.selection = doc.selection.clone().into_single();
                } else if let Some(lf) = self.last_find {
                    let rev = match lf.dir {
                        Direction::Forward => Direction::Backward,
                        Direction::Backward => Direction::Forward,
                    };
                    self.dispatch_motion(
                        doc,
                        MotionSpec::FindChar {
                            ch: lf.ch,
                            dir: rev,
                            till: lf.till,
                            repeat: true,
                        },
                        effects,
                    );
                }
            }

            // Motions
            'h' => self.dispatch_motion(doc, MotionSpec::Left, effects),
            'j' => self.dispatch_motion(doc, MotionSpec::Down, effects),
            'k' => self.dispatch_motion(doc, MotionSpec::Up, effects),
            'l' => self.dispatch_motion(doc, MotionSpec::Right, effects),
            'w' => self.dispatch_motion(doc, MotionSpec::WordForward { long: false }, effects),
            'W' => self.dispatch_motion(doc, MotionSpec::WordForward { long: true }, effects),
            'b' => self.dispatch_motion(doc, MotionSpec::WordBackward { long: false }, effects),
            'B' => self.dispatch_motion(doc, MotionSpec::WordBackward { long: true }, effects),
            'e' => self.dispatch_motion(doc, MotionSpec::WordEnd { long: false }, effects),
            'E' => self.dispatch_motion(doc, MotionSpec::WordEnd { long: true }, effects),
            '0' => self.dispatch_motion(doc, MotionSpec::LineStart, effects),
            '^' => self.dispatch_motion(doc, MotionSpec::FirstNonWhitespace, effects),
            '$' => self.dispatch_motion(doc, MotionSpec::LineEnd, effects),
            'G' => {
                let explicit = if self.pending.has_explicit_count() {
                    Some(self.pending.effective_count())
                } else {
                    None
                };
                self.dispatch_motion(doc, MotionSpec::DocEnd { explicit_line: explicit }, effects);
            }
            '%' => self.dispatch_motion(doc, MotionSpec::MatchingBracket, effects),
            '}' => self.dispatch_motion(doc, MotionSpec::ParagraphForward, effects),
            '{' => self.dispatch_motion(doc, MotionSpec::ParagraphBackward, effects),

            // Operators (Normal mode)
            'd' => self.pending.operator = Some(Operator::Delete),
            'c' => self.pending.operator = Some(Operator::Change),
            'y' => self.pending.operator = Some(Operator::Yank),
            '>' => self.pending.operator = Some(Operator::Indent),
            '<' => self.pending.operator = Some(Operator::Dedent),
            '=' => self.start_operator(doc, Operator::Unsupported("="), effects),
            '!' => self.start_operator(doc, Operator::Unsupported("!"), effects),

            // Helix cursor rotation
            ')' if self.pending.operator.is_none() => {
                doc.selection = doc.selection.clone().rotate(1);
            }
            '(' if self.pending.operator.is_none() => {
                doc.selection = doc.selection.clone().rotate(-1);
            }

            // Shorthand operators
            'D' => {
                self.pending.operator = Some(Operator::Delete);
                self.dispatch_motion(doc, MotionSpec::LineEnd, effects);
            }
            'C' => {
                self.pending.operator = Some(Operator::Change);
                self.dispatch_motion(doc, MotionSpec::LineEnd, effects);
            }
            'Y' => {
                self.apply_linewise_operator(doc, Operator::Yank, effects);
            }
            'x' => {
                let count = self.pending.effective_count();
                let reg = self.pending.register;
                self.begin_repeat_recording();
                self.delete_chars_at_cursors(doc, count, false, reg);
                self.finish_repeat_recording();
                self.pending.clear();
            }
            'X' => {
                let count = self.pending.effective_count();
                let reg = self.pending.register;
                self.begin_repeat_recording();
                self.delete_chars_at_cursors(doc, count, true, reg);
                self.finish_repeat_recording();
                self.pending.clear();
            }
            's' => {
                self.pending.operator = Some(Operator::Change);
                self.dispatch_motion(doc, MotionSpec::Right, effects);
            }
            'S' => {
                self.apply_linewise_operator(doc, Operator::Change, effects);
            }
            'r' => {
                self.pending.prefix = Some(PrefixKey::ReplaceChar);
            }
            'R' => {
                self.pending.clear();
                self.begin_repeat_recording();
                doc.begin_undo_group();
                self.mode = Mode::Replace;
            }
            '~' => {
                let count = self.pending.effective_count();
                self.begin_repeat_recording();
                self.toggle_case_at_cursors(doc, count);
                self.finish_repeat_recording();
                self.pending.clear();
            }
            'J' => self.join(doc, false),

            // Insert entry
            'i' => {
                self.pending.clear();
                self.begin_repeat_recording();
                doc.begin_undo_group();
                self.mode = Mode::Insert;
            }
            'I' => {
                self.pending.clear();
                self.begin_repeat_recording();
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let pos = movement::move_first_non_whitespace(slice, r.cursor(slice));
                    let only_spaces = pos < slice.len_chars() && matches!(slice.char(pos), ' ' | '\t');
                    Range::point(pos + usize::from(only_spaces))
                });
                doc.begin_undo_group();
                self.mode = Mode::Insert;
            }
            'a' => {
                self.pending.clear();
                self.begin_repeat_recording();
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let pos = r.cursor(slice);
                    let line = slice.char_to_line(pos.min(slice.len_chars().saturating_sub(1)));
                    let line_end = movement::line_end_exclusive(slice, line);
                    Range::point((pos + 1).min(line_end))
                });
                doc.begin_undo_group();
                self.mode = Mode::Insert;
            }
            'A' => {
                self.pending.clear();
                self.begin_repeat_recording();
                let slice = doc.text.slice(..);
                doc.selection = doc.selection.clone().transform(|r| {
                    let pos = r.cursor(slice);
                    let line = slice.char_to_line(pos.min(slice.len_chars().saturating_sub(1)));
                    Range::point(movement::line_end_exclusive(slice, line))
                });
                doc.begin_undo_group();
                self.mode = Mode::Insert;
            }
            'o' => {
                self.pending.clear();
                self.begin_repeat_recording();
                self.open_line(doc, true);
                self.mode = Mode::Insert;
            }
            'O' => {
                self.pending.clear();
                self.begin_repeat_recording();
                self.open_line(doc, false);
                self.mode = Mode::Insert;
            }

            // Paste
            'p' => {
                let reg = self.pending.register;
                self.begin_repeat_recording();
                self.paste(doc, reg, true);
                self.finish_repeat_recording();
                self.pending.clear();
            }
            'P' => {
                let reg = self.pending.register;
                self.begin_repeat_recording();
                self.paste(doc, reg, false);
                self.finish_repeat_recording();
                self.pending.clear();
            }

            // Visual modes
            'v' => self.toggle_visual(doc, Mode::Visual),
            'V' => self.toggle_visual(doc, Mode::VisualLine),

            // Undo & Dot Repeat
            'u' => {
                self.pending.clear();
                if doc.undo() {
                    leave_selection(doc);
                    effects.push(EditorEffect::StatusMessage("Undo".into()));
                } else {
                    effects.push(EditorEffect::StatusMessage("Already at oldest change".into()));
                }
            }
            '.' => {
                let count = self.pending.has_explicit_count().then(|| self.pending.effective_count());
                self.pending.clear();
                if !self.last_repeat.is_empty() && !self.replaying_repeat {
                    if let Some(count) = count {
                        self.last_repeat = with_count(&self.last_repeat, count);
                    }
                    let seq = self.last_repeat.clone();
                    self.replaying_repeat = true;
                    for k in seq {
                        let sub = self.process_key(doc, k);
                        effects.extend(sub);
                        if self.failed {
                            // The rest was meant for Insert mode or a later step.
                            break;
                        }
                    }
                    self.replaying_repeat = false;
                }
            }

            // Macros. A typed `q` that ends a recording never gets here.
            'q' if self.pending.operator.is_none() && !self.replaying_macro => {
                self.pending.prefix = Some(PrefixKey::RecordMacro);
            }
            '@' if self.pending.operator.is_none() => {
                self.pending.prefix = Some(PrefixKey::PlayMacro);
            }

            // Command / Search prompts
            ':' => {
                self.leave_visual(doc);
                self.open_prompt(Mode::Command);
            }
            '/' => {
                self.open_prompt(Mode::Search { forward: true });
            }
            '?' => {
                self.open_prompt(Mode::Search { forward: false });
            }
            'n' => self.search_motion(doc, self.last_search_forward, effects),
            'N' => self.search_motion(doc, !self.last_search_forward, effects),
            '*' | '#' => {
                self.pending.clear();
                let pos = self.cursor(doc);
                let word = textobject::word_object(
                    doc.text.slice(..),
                    pos,
                    TextObjectType::Inside,
                    false,
                );
                // It is empty on a line break.
                if let Some((a, b)) = word.filter(|(a, b)| a < b) {
                    let word = doc.text.slice(a..b).to_string();
                    self.last_search = format!(r"\b{}\b", regex::escape(&word));
                    self.last_search_forward = c == '*';
                    self.search_highlight_active = true;
                    // From the start of the word, so that `#` does not find the word itself.
                    self.jump_search_match(doc, a, c == '*', effects);
                } else {
                    self.failed = true;
                }
            }
            'K' => {
                self.pending.clear();
                effects.push(EditorEffect::LspHover);
            }
            _ => {
                self.pending.clear();
                self.failed = true;
            }
        }
    }

    fn handle_prefix(
        &mut self,
        doc: &mut Document,
        prefix: PrefixKey,
        key: KeyEvent,
        effects: &mut Vec<EditorEffect>,
    ) {
        self.pending.prefix = None;
        let KeyCode::Char(c) = key.code else {
            self.pending.clear();
            return;
        };

        match prefix {
            PrefixKey::Space => {
                self.pending.clear();
                match c {
                    'e' => effects.push(EditorEffect::ToggleFileExplorer),
                    'E' => effects.push(EditorEffect::OpenFileExplorer { path: None }),
                    'f' => effects.push(EditorEffect::OpenFilePicker),
                    'b' => effects.push(EditorEffect::OpenBufferPicker),
                    '/' => effects.push(EditorEffect::OpenGrepPicker),
                    'd' => effects.push(EditorEffect::OpenDiagnosticsPicker),
                    's' => effects.push(EditorEffect::OpenSymbolPicker),
                    'k' => effects.push(EditorEffect::LspHover),
                    'r' => effects.push(EditorEffect::LspRename),
                    'a' => effects.push(EditorEffect::LspCodeAction),
                    '?' => effects.push(EditorEffect::OpenHelp),
                    _ => {}
                }
            }
            PrefixKey::G if self.pending.operator.is_some() && !matches!(c, 'g' | 'e' | 'E') => {
                self.pending.clear();
                self.failed = true;
            }
            PrefixKey::LeftBracket | PrefixKey::RightBracket
                if self.pending.operator.is_some() && c == 'd' =>
            {
                self.pending.clear();
                self.failed = true;
            }
            PrefixKey::G => match c {
                'g' => self.dispatch_motion(doc, MotionSpec::DocStart, effects),
                'e' => self.dispatch_motion(doc, MotionSpec::PrevWordEnd { long: false }, effects),
                'E' => self.dispatch_motion(doc, MotionSpec::PrevWordEnd { long: true }, effects),
                'd' => {
                    self.pending.clear();
                    effects.push(EditorEffect::LspGotoDefinition);
                }
                'r' => {
                    self.pending.clear();
                    effects.push(EditorEffect::LspReferences);
                }
                'v' => {
                    self.pending.clear();
                    if let Some(last) = self.last_visual.clone() {
                        self.mode = last.mode;
                        let ends = last.ends.clamp(doc.text.len_chars());
                        let cursor = ends.primary().cursor(doc.text.slice(..));
                        self.goal_cols = (doc.version, vec![(cursor, last.goal_col)]);
                        self.select_visual(doc, ends);
                    }
                }
                'u' => self.start_operator(doc, Operator::Lowercase, effects),
                'U' => self.start_operator(doc, Operator::Uppercase, effects),
                '~' => self.start_operator(doc, Operator::ToggleCase, effects),
                'J' => self.join(doc, true),
                'q' => self.start_operator(doc, Operator::Unsupported("gq"), effects),
                'w' => self.start_operator(doc, Operator::Unsupported("gw"), effects),
                'c' => self.start_operator(doc, Operator::Unsupported("gc"), effects),
                '?' => self.start_operator(doc, Operator::Unsupported("g?"), effects),
                _ => self.pending.clear(),
            },
            PrefixKey::LeftBracket => match c {
                'f' => self.dispatch_motion(
                    doc,
                    MotionSpec::AstJump {
                        kind: AstObjectKind::Function,
                        forward: false,
                    },
                    effects,
                ),
                'c' => self.dispatch_motion(
                    doc,
                    MotionSpec::AstJump {
                        kind: AstObjectKind::Class,
                        forward: false,
                    },
                    effects,
                ),
                'd' => {
                    self.pending.clear();
                    effects.push(EditorEffect::PrevDiagnostic);
                }
                _ => self.pending.clear(),
            },
            PrefixKey::RightBracket => match c {
                'f' => self.dispatch_motion(
                    doc,
                    MotionSpec::AstJump {
                        kind: AstObjectKind::Function,
                        forward: true,
                    },
                    effects,
                ),
                'c' => self.dispatch_motion(
                    doc,
                    MotionSpec::AstJump {
                        kind: AstObjectKind::Class,
                        forward: true,
                    },
                    effects,
                ),
                'd' => {
                    self.pending.clear();
                    effects.push(EditorEffect::NextDiagnostic);
                }
                _ => self.pending.clear(),
            },
            PrefixKey::Z => {
                self.pending.clear();
                match c {
                    'z' => effects.push(EditorEffect::CenterView),
                    't' => effects.push(EditorEffect::TopView),
                    'b' => effects.push(EditorEffect::BottomView),
                    'f' => self.start_operator(doc, Operator::Unsupported("zf"), effects),
                    _ => {}
                }
            }
            PrefixKey::CtrlW => {
                self.pending.clear();
                match c {
                    'v' => effects.push(EditorEffect::SplitVertical),
                    's' => effects.push(EditorEffect::SplitHorizontal),
                    'h' => effects.push(EditorEffect::WindowFocus(WindowDir::Left)),
                    'j' => effects.push(EditorEffect::WindowFocus(WindowDir::Down)),
                    'k' => effects.push(EditorEffect::WindowFocus(WindowDir::Up)),
                    'l' => effects.push(EditorEffect::WindowFocus(WindowDir::Right)),
                    'q' | 'c' => effects.push(EditorEffect::WindowClose),
                    'w' => effects.push(EditorEffect::WindowNext),
                    _ => {}
                }
            }
            PrefixKey::Find { dir, till } => {
                self.last_find = Some(LastFind { ch: c, dir, till });
                self.dispatch_motion(doc, MotionSpec::FindChar { ch: c, dir, till, repeat: false }, effects);
            }
            PrefixKey::ReplaceChar if self.mode.is_visual() => {
                self.apply_operator_visual(doc, Operator::Replace(c), effects);
            }
            PrefixKey::ReplaceChar => {
                let count = self.pending.effective_count();
                self.begin_repeat_recording();
                let len = doc.text.len_chars();
                let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                    let pos = r.cursor(doc.text.slice(..));
                    let line = doc.text.char_to_line(pos.min(len.saturating_sub(1)));
                    let line_end = movement::line_end_exclusive(doc.text.slice(..), line);
                    if pos + count <= line_end {
                        let rep: String = std::iter::repeat_n(c, count).collect();
                        (pos, pos + count, Some(rep))
                    } else {
                        (pos, pos, None)
                    }
                });
                let new_sel = doc.selection.clone().transform(|r| {
                    let slice = doc.text.slice(..);
                    let pos = r.cursor(slice);
                    let line = slice.char_to_line(pos.min(len.saturating_sub(1)));
                    let fits = pos + count <= movement::line_end_exclusive(slice, line);
                    Range::point(if fits { pos + count - 1 } else { pos })
                });
                doc.commit(tx.with_selection(new_sel));
                self.finish_repeat_recording();
                self.pending.clear();
            }
            PrefixKey::SetMark => {
                let pos = self.cursor(doc);
                doc.marks.insert(c, pos);
                effects.push(EditorEffect::StatusMessage(format!("Mark '{c}' set")));
                self.pending.clear();
            }
            PrefixKey::RecordMacro => {
                self.pending.clear();
                if c.is_ascii_alphanumeric() {
                    self.recording_macro = Some((c, Vec::new()));
                } else {
                    self.failed = true;
                }
            }
            PrefixKey::PlayMacro => {
                let count = self.pending.effective_count();
                self.pending.clear();
                self.play_macro(c, count, effects);
            }
            PrefixKey::JumpMark { line_start } => {
                self.dispatch_motion(
                    doc,
                    MotionSpec::Mark {
                        name: c,
                        line_start,
                    },
                    effects,
                );
            }
            PrefixKey::TextObject(obj_type) => {
                let target = match c {
                    'w' => Some(TextObjectTarget::Word { long: false }),
                    'W' => Some(TextObjectTarget::Word { long: true }),
                    'p' => Some(TextObjectTarget::Paragraph),
                    '(' | ')' | 'b' => Some(TextObjectTarget::Pair('(', ')')),
                    '{' | '}' | 'B' => Some(TextObjectTarget::Pair('{', '}')),
                    '[' | ']' => Some(TextObjectTarget::Pair('[', ']')),
                    '<' | '>' => Some(TextObjectTarget::Pair('<', '>')),
                    '"' => Some(TextObjectTarget::Quote('"')),
                    '\'' => Some(TextObjectTarget::Quote('\'')),
                    '`' => Some(TextObjectTarget::Quote('`')),
                    'f' => Some(TextObjectTarget::Ast(AstObjectKind::Function)),
                    'c' => Some(TextObjectTarget::Ast(AstObjectKind::Class)),
                    'a' => Some(TextObjectTarget::Ast(AstObjectKind::Argument)),
                    'm' => Some(TextObjectTarget::Ast(AstObjectKind::Comment)),
                    _ => None,
                };
                if let Some(target) = target {
                    self.apply_text_object(doc, obj_type, target, effects);
                } else {
                    self.pending.clear();
                }
            }
        }
    }

    fn resolve_text_object_at(
        doc: &Document,
        pos: usize,
        obj_type: TextObjectType,
        target: &TextObjectTarget,
    ) -> Option<(usize, usize)> {
        let slice = doc.text.slice(..);
        match target {
            TextObjectTarget::Word { long } => textobject::word_object(slice, pos, obj_type, *long),
            TextObjectTarget::Paragraph => textobject::paragraph_object(slice, pos, obj_type),
            TextObjectTarget::Pair(open, close) => {
                textobject::surround_pair_object(slice, pos, *open, *close, obj_type)
            }
            TextObjectTarget::Quote(q) => textobject::quote_object(slice, pos, *q, obj_type),
            TextObjectTarget::Ast(kind) => doc
                .syntax
                .as_ref()
                .and_then(|s| s.text_object(&doc.text, pos, *kind, obj_type)),
        }
    }

    fn apply_text_object(
        &mut self,
        doc: &mut Document,
        obj_type: TextObjectType,
        target: TextObjectTarget,
        effects: &mut Vec<EditorEffect>,
    ) {
        if let Some(op) = self.pending.operator {
            let reg = self.pending.register;
            let ranges: Vec<(usize, usize)> = doc
                .selection
                .iter()
                .filter_map(|r| {
                    let pos = r.cursor(doc.text.slice(..));
                    Self::resolve_text_object_at(doc, pos, obj_type, &target)
                })
                .collect();
            self.pending.clear();
            if ranges.is_empty() {
                self.failed = true;
            } else {
                let slice = doc.text.slice(..);
                let is_line_start = |pos: usize| slice.line_to_char(slice.char_to_line(pos)) == pos;
                let is_whole_lines = |&(a, b): &(usize, usize)| a < b && is_line_start(a) && is_line_start(b);
                let linewise = match target {
                    TextObjectTarget::Paragraph => true,
                    TextObjectTarget::Pair(..) => ranges.iter().all(is_whole_lines),
                    _ => false,
                };
                let cursors = doc.selection.clone().transform(|r| {
                    let pos = r.cursor(doc.text.slice(..));
                    let object = Self::resolve_text_object_at(doc, pos, obj_type, &target);
                    Range::point(object.map_or(pos, |(a, _)| a))
                });
                self.execute_repeatable_operator(doc, op, &ranges, cursors, linewise, reg, effects);
            }
        } else if self.mode.is_visual() {
            // Select text object for every cursor in Visual mode!
            self.failed = true;
            let ends = self.visual_ends(doc);
            let new_ranges: SmallVec<[Range; 1]> = ends
                .iter()
                .map(|&r| {
                    let pos = r.cursor(doc.text.slice(..));
                    match Self::resolve_text_object_at(doc, pos, obj_type, &target) {
                        Some((a, b)) if a < b => {
                            self.failed = false;
                            Range::new(a, b)
                        }
                        _ => r,
                    }
                })
                .collect();
            if !self.failed {
                self.mode = match target {
                    TextObjectTarget::Paragraph => Mode::VisualLine,
                    _ => Mode::Visual,
                };
                self.select_visual(doc, Selection::new(new_ranges, ends.primary_index()));
            }
            self.pending.clear();
        } else {
            self.pending.clear();
        }
    }

    fn dispatch_motion(
        &mut self,
        doc: &mut Document,
        motion: MotionSpec,
        effects: &mut Vec<EditorEffect>,
    ) {
        let count = self.pending.effective_count();
        if self.is_stuck(doc, &motion, count) {
            // An operator still applies where the motion merely ran out of text (`dw` on the
            // last word), but not where it had no target (`dj` on the last line, `dfx`).
            let has_no_target = matches!(
                motion,
                MotionSpec::Down
                    | MotionSpec::Up
                    | MotionSpec::WordBackward { .. }
                    | MotionSpec::PrevWordEnd { .. }
                    | MotionSpec::FindChar { .. }
                    | MotionSpec::MatchingBracket
                    | MotionSpec::AstJump { .. }
                    | MotionSpec::Mark { .. }
            );
            if self.pending.operator.is_none() {
                self.failed = true;
            } else if has_no_target {
                self.failed = true;
                self.pending.clear();
                return;
            }
        }

        if let Some(op) = self.pending.operator {
            // Verb -> Motion composition! Compute (from, to) per cursor across all multi-cursors!
            let reg = self.pending.register;
            let (ranges, linewise) = self.compute_operator_motion_ranges(doc, &motion, count, op);
            let cursors = doc.selection.clone().transform(|r| {
                let pos = r.cursor(doc.text.slice(..));
                Range::point(pos.min(self.apply_single_motion(doc, pos, &motion, count)))
            });
            self.pending.clear();
            if !ranges.is_empty() {
                self.execute_repeatable_operator(doc, op, &ranges, cursors, linewise, reg, effects);
            }
            return;
        }

        // Normal and Visual movement across ALL cursors!
        let slice = doc.text.slice(..);
        let ends = self.visual_ends(doc);
        let targets: Vec<usize> = ends
            .iter()
            .map(|r| self.apply_single_motion(doc, r.cursor(slice), &motion, count))
            .collect();
        let goal_cols = targets.iter().zip(ends.iter()).filter_map(|(&target, r)| {
            let pos = r.cursor(slice);
            match motion {
                MotionSpec::Down | MotionSpec::Up => Some((target, self.goal_col(doc, pos))),
                // A motion that found nowhere to go keeps the column.
                MotionSpec::Left | MotionSpec::Right | MotionSpec::FindChar { .. } if target == pos => {
                    Some((target, self.goal_col(doc, pos)))
                }
                MotionSpec::LineEnd => Some((target, usize::MAX)),
                _ => None,
            }
        });
        self.goal_cols = (doc.version, goal_cols.collect());
        let mut targets = targets.into_iter();
        self.move_cursors(doc, |pos| targets.next().unwrap_or(pos));
        self.pending.clear();
    }

    /// The column `j` and `k` aim for from the cursor at `pos`.
    fn goal_col(&self, doc: &Document, pos: usize) -> usize {
        let (version, cols) = &self.goal_cols;
        let known = cols.iter().find(|(cursor, _)| *cursor == pos && *version == doc.version);
        known.map_or_else(|| pos - movement::move_line_start(doc.text.slice(..), pos), |&(_, col)| col)
    }

    /// Whether `motion` has nowhere to go from any cursor.
    fn is_stuck(&self, doc: &Document, motion: &MotionSpec, count: usize) -> bool {
        let slice = doc.text.slice(..);
        let line_of = |pos: usize| slice.char_to_line(pos.min(slice.len_chars()));
        self.visual_ends(doc).iter().all(|r| {
            let pos = r.cursor(slice);
            match motion {
                MotionSpec::LineStart
                | MotionSpec::FirstNonWhitespace
                | MotionSpec::LineEnd
                | MotionSpec::DocStart
                | MotionSpec::DocEnd { .. } => false,
                MotionSpec::Mark { name, .. } => !doc.marks.contains_key(name),
                MotionSpec::MatchingBracket => {
                    movement::find_matching_bracket(slice, pos).is_none()
                }
                MotionSpec::FindChar { ch, dir, till, repeat } => {
                    find_char(slice, pos, *ch, *dir, *till, *repeat, count).is_none()
                }
                MotionSpec::Down | MotionSpec::Up => {
                    line_of(self.apply_single_motion(doc, pos, motion, count)) == line_of(pos)
                }
                MotionSpec::Right if self.mode.is_visual() => {
                    self.apply_single_motion(doc, pos, motion, count) == pos
                }
                _ => {
                    let target = self.apply_single_motion(doc, pos, motion, count);
                    target == pos || movement::clamp_normal_pos(slice, target) == pos
                }
            }
        })
    }

    fn apply_single_motion(
        &self,
        doc: &Document,
        pos: usize,
        motion: &MotionSpec,
        count: usize,
    ) -> usize {
        let slice = doc.text.slice(..);
        // The cursor can be on the line break in the Visual modes.
        let visual = self.mode.is_visual();
        match motion {
            MotionSpec::Left => {
                movement::move_horizontally(slice, pos, Direction::Backward, count, visual)
            }
            MotionSpec::Right => {
                movement::move_horizontally(slice, pos, Direction::Forward, count, visual)
            }
            MotionSpec::Down | MotionSpec::Up => {
                let down = matches!(motion, MotionSpec::Down);
                let dir = if down { Direction::Forward } else { Direction::Backward };
                let col = self.goal_col(doc, pos);
                let (target, _) = movement::move_vertically(slice, pos, dir, count, Some(col), visual);
                // On the first and the last line the cursor stays where it is.
                if slice.char_to_line(target) == slice.char_to_line(pos.min(slice.len_chars())) {
                    pos
                } else {
                    target
                }
            }
            MotionSpec::WordForward { long } => {
                // On the last line break there is nowhere to go.
                movement::move_next_word_start(slice, pos, *long, count).max(pos)
            }
            MotionSpec::WordBackward { long } => {
                movement::move_prev_word_start(slice, pos, *long, count)
            }
            MotionSpec::WordEnd { long } => {
                // Not in the middle of a Windows line break.
                let last_line = movement::effective_line_count(slice) - 1;
                movement::move_next_word_end(slice, pos, *long, count)
                    .min(movement::line_end_exclusive(slice, last_line))
            }
            MotionSpec::PrevWordEnd { long } => {
                movement::move_prev_word_end(slice, pos, *long, count)
            }
            MotionSpec::LineStart => movement::move_line_start(slice, pos),
            MotionSpec::FirstNonWhitespace => movement::move_first_non_whitespace(slice, pos),
            MotionSpec::LineEnd => {
                let end = Some(usize::MAX);
                movement::move_vertically(slice, pos, Direction::Forward, count - 1, end, visual).0
            }
            MotionSpec::DocStart => movement::move_to_line(slice, if count > 1 { count } else { 1 }),
            MotionSpec::DocEnd { explicit_line } => {
                let target = explicit_line.unwrap_or_else(|| movement::effective_line_count(slice));
                movement::move_to_line(slice, target)
            }
            MotionSpec::MatchingBracket => {
                movement::find_matching_bracket(slice, pos).unwrap_or(pos)
            }
            MotionSpec::ParagraphForward => {
                movement::move_paragraph(slice, pos, Direction::Forward, count)
            }
            MotionSpec::ParagraphBackward => {
                movement::move_paragraph(slice, pos, Direction::Backward, count)
            }
            MotionSpec::FindChar { ch, dir, till, repeat } => {
                find_char(slice, pos, *ch, *dir, *till, *repeat, count).unwrap_or(pos)
            }
            MotionSpec::AstJump { kind, forward } => doc
                .syntax
                .as_ref()
                .and_then(|s| s.jump_ast_object(&doc.text, pos, *kind, *forward))
                .unwrap_or(pos),
            MotionSpec::Mark { name, line_start } => {
                if let Some(&mpos) = doc.marks.get(name) {
                    let mpos = mpos.min(slice.len_chars());
                    if *line_start {
                        movement::move_first_non_whitespace(slice, mpos)
                    } else {
                        mpos
                    }
                } else {
                    pos
                }
            }
            MotionSpec::SearchMatch { forward } => (0..count)
                .fold(pos, |pos, _| self.find_match(doc, pos, *forward).unwrap_or(pos)),
        }
    }

    /// The text an operator applies to for each cursor, and whether it is whole lines.
    fn compute_operator_motion_ranges(
        &self,
        doc: &Document,
        motion: &MotionSpec,
        count: usize,
        op: Operator,
    ) -> (Vec<(usize, usize)>, bool) {
        let slice = doc.text.slice(..);
        let len = slice.len_chars();
        let linewise = matches!(
            motion,
            MotionSpec::Down
                | MotionSpec::Up
                | MotionSpec::DocStart
                | MotionSpec::DocEnd { .. }
                | MotionSpec::Mark { line_start: true, .. }
        );
        let paragraph = matches!(motion, MotionSpec::ParagraphForward | MotionSpec::ParagraphBackward);
        let inclusive = matches!(
            motion,
            MotionSpec::WordEnd { .. }
                | MotionSpec::PrevWordEnd { .. }
                | MotionSpec::MatchingBracket
                | MotionSpec::FindChar {
                    dir: Direction::Forward,
                    ..
                }
        );

        let mut ranges = Vec::new();
        // Whether all ranges turned out to be whole lines.
        let mut all_linewise = true;
        for r in doc.selection.iter() {
            let start = r.cursor(slice);
            let end = match motion {
                MotionSpec::WordForward { long } => {
                    let on_word = start < len && !slice.char(start).is_whitespace();
                    if op == Operator::Change && on_word {
                        // Vim quirk: `cw` acts like `ce` (doesn't eat trailing space)! Unlike
                        // `ce` it stays in the word when it is on its last character.
                        let e = movement::word_end_at(slice, start, *long);
                        movement::move_next_word_end(slice, e, *long, count - 1) + 1
                    } else {
                        movement::move_next_word_start_operator(slice, start, *long, count)
                    }
                }
                MotionSpec::LineEnd => {
                    let last = self.apply_single_motion(doc, start, motion, count);
                    let line = slice.char_to_line(last.min(len.saturating_sub(1)));
                    movement::line_end_exclusive(slice, line)
                }
                MotionSpec::Right => {
                    let line = slice.char_to_line(start.min(len.saturating_sub(1)));
                    let line_end = movement::line_end_exclusive(slice, line);
                    (start + count).min(line_end)
                }
                _ => self.apply_single_motion(doc, start, motion, count),
            };
            if let MotionSpec::FindChar { ch, dir, till, repeat } = motion {
                if find_char(slice, start, *ch, *dir, *till, *repeat, count).is_none() {
                    continue;
                }
            }

            let (lo, mut hi) = (start.min(end), start.max(end));
            if linewise {
                ranges.push(lines_around(slice, lo, hi));
                continue;
            }
            let hi_line = slice.char_to_line(hi.min(len.saturating_sub(1)));
            if inclusive {
                hi = (hi + 1).min(movement::line_end_exclusive(slice, hi_line)).max(lo);
            } else if paragraph
                && hi_line + 1 == movement::effective_line_count(slice)
                && end == hi
                && !is_blank_line(slice, hi_line)
            {
                hi = movement::line_end_exclusive(slice, hi_line);
            } else if hi > lo && slice.char_to_line(lo) < hi_line && hi == slice.line_to_char(hi_line) {
                // Like Vim, stop before the line break in front of the target, or take whole
                // lines if only indentation comes before the start.
                if lo <= movement::move_first_non_whitespace(slice, lo) {
                    ranges.push(lines_around(slice, lo, hi - 1));
                    continue;
                }
                hi = movement::line_end_exclusive(slice, hi_line - 1);
            }
            // On an empty line there is nothing to change, but one can still type there.
            if lo < hi || op == Operator::Change {
                all_linewise = false;
                ranges.push((lo, hi));
            }
        }
        // Vim deletes whole lines where nothing but spaces would be left of them.
        let leaves_only_spaces = |&(lo, hi): &(usize, usize)| {
            let (first, last) = (slice.char_to_line(lo), slice.char_to_line(hi));
            let is_space = |range: std::ops::Range<usize>| slice.slice(range).chars().all(char::is_whitespace);
            first < last
                && is_space(slice.line_to_char(first)..lo)
                && is_space(hi..movement::line_end_exclusive(slice, last))
        };
        if op == Operator::Delete && !linewise && !all_linewise && ranges.iter().all(leaves_only_spaces) {
            ranges = ranges.iter().map(|&(lo, hi)| lines_around(slice, lo, hi)).collect();
            all_linewise = true;
        }
        let all_linewise = all_linewise && !ranges.is_empty();
        (ranges, linewise || all_linewise)
    }

    fn apply_linewise_operator(
        &mut self,
        doc: &mut Document,
        op: Operator,
        effects: &mut Vec<EditorEffect>,
    ) {
        let count = self.pending.effective_count();
        let reg = self.pending.register;
        let slice = doc.text.slice(..);
        let total = movement::effective_line_count(slice);
        let len = slice.len_chars();

        let mut ranges: Vec<(usize, usize)> = doc
            .selection
            .iter()
            .map(|r| {
                let pos = r.cursor(slice);
                let start_line = slice.char_to_line(pos.min(len.saturating_sub(1))).min(total.saturating_sub(1));
                let end_line = (start_line + count.saturating_sub(1)).min(total.saturating_sub(1));
                lines_around(slice, slice.line_to_char(start_line), slice.line_to_char(end_line))
            })
            .collect();
        ranges.sort_unstable();
        ranges.dedup();

        let cursors = doc.selection.clone();
        self.pending.clear();
        self.execute_repeatable_operator(doc, op, &ranges, cursors, true, reg, effects);
    }

    /// Run a Normal-mode operator and record it for `.`. Yanks are not repeatable, and
    /// `c` keeps recording until Insert mode ends.
    #[allow(clippy::too_many_arguments)]
    fn execute_repeatable_operator(
        &mut self,
        doc: &mut Document,
        op: Operator,
        ranges: &[(usize, usize)],
        cursors: Selection,
        linewise: bool,
        reg: Option<char>,
        effects: &mut Vec<EditorEffect>,
    ) {
        let repeatable = !matches!(op, Operator::Yank | Operator::Unsupported(_));
        if repeatable {
            self.begin_repeat_recording();
        }
        self.execute_operator_on_ranges(doc, op, ranges, cursors, linewise, reg, effects);
        if repeatable && op != Operator::Change {
            self.finish_repeat_recording();
        }
    }

    /// Apply `op` to the selection, or wait for its motion in Normal mode.
    fn start_operator(&mut self, doc: &mut Document, op: Operator, effects: &mut Vec<EditorEffect>) {
        if self.mode.is_visual() {
            self.apply_operator_visual(doc, op, effects);
        } else {
            self.pending.operator = Some(op);
        }
    }

    fn apply_operator_visual(
        &mut self,
        doc: &mut Document,
        op: Operator,
        effects: &mut Vec<EditorEffect>,
    ) {
        let reg = self.pending.register;
        let linewise = self.mode == Mode::VisualLine;
        if !matches!(op, Operator::Yank | Operator::Unsupported(_)) {
            self.forget_repeat();
        }
        self.remember_visual(doc);
        if self.mode == Mode::VisualBlock && op != Operator::Change {
            doc.selection = rows_with_text(doc);
        }
        let ranges: Vec<(usize, usize)> =
            doc.selection.iter().map(|r| (r.from(), r.to())).collect();
        self.mode = Mode::Normal;
        self.visual_shape = None;
        self.pending.clear();
        let cursors = starts_of(&ranges);
        if let Operator::Unsupported(_) = op {
            doc.selection = normal_cursors(doc.text.slice(..), &cursors);
        }
        self.execute_operator_on_ranges(doc, op, &ranges, cursors, linewise, reg, effects);
    }

    /// Apply `op` to `ranges`. `cursors` is where the cursors belong if it moves no text.
    #[allow(clippy::too_many_arguments)]
    fn execute_operator_on_ranges(
        &mut self,
        doc: &mut Document,
        op: Operator,
        ranges: &[(usize, usize)],
        cursors: Selection,
        linewise: bool,
        reg: Option<char>,
        effects: &mut Vec<EditorEffect>,
    ) {
        let yanked: Vec<String> = ranges
            .iter()
            .map(|&(a, b)| doc.text.slice(a..b).to_string())
            .collect();
        // The cursors at the start of their ranges, once `changes` are made.
        let starts_after = |changes: &ChangeSet| {
            cursors.clone().transform(|r| {
                let covers = |&&(a, b): &&(usize, usize)| a <= r.head && r.head <= b;
                let start = ranges.iter().rev().find(covers).map_or(r.head, |&(a, _)| a);
                Range::point(changes.map_pos(start, Assoc::Before))
            })
        };

        match op {
            Operator::Yank => {
                let to_clipboard = self.registers.targets_clipboard(reg);
                self.registers
                    .write(reg, RegisterContent::multi(yanked, linewise), true);
                doc.selection = normal_cursors(doc.text.slice(..), &cursors);
                let suffix = if to_clipboard { " (clipboard)" } else { "" };
                effects.push(EditorEffect::StatusMessage(format!(
                    "Yanked {} range(s){suffix}",
                    ranges.len()
                )));
            }
            Operator::Delete => {
                self.registers
                    .write(reg, RegisterContent::multi(yanked, linewise), false);
                let tx = Transaction::delete(&doc.text, ranges.iter().copied());
                let starts = starts_after(&tx.changes);
                doc.commit(tx.with_selection(starts));
                let slice = doc.text.slice(..);
                // There may be no line left where the deleted text was.
                let last_line = movement::effective_line_count(slice) - 1;
                doc.selection = doc.selection.clone().transform(|r| {
                    Range::point(if linewise {
                        let pos = r.head.min(slice.line_to_char(last_line));
                        movement::move_first_non_whitespace(slice, pos)
                    } else {
                        let pos = r.head.min(movement::line_end_exclusive(slice, last_line));
                        movement::clamp_normal_pos(slice, pos)
                    })
                });
            }
            Operator::Change => {
                self.registers
                    .write(reg, RegisterContent::multi(yanked, linewise), false);
                doc.begin_undo_group();
                // Changing whole lines leaves one with the same indentation to type on.
                let replaced: Vec<(usize, usize)> = ranges
                    .iter()
                    .map(|&(a, b)| {
                        if !linewise || a == b {
                            return (a, b);
                        }
                        let end = b - usize::from(doc.text.char(b - 1) == '\n');
                        let is_indent = |c: &char| matches!(c, ' ' | '\t');
                        let indent = doc.text.slice(a..end).chars().take_while(is_indent).count();
                        (a + indent, end)
                    })
                    .collect();
                let tx = Transaction::delete(&doc.text, replaced.iter().copied());
                let new_ranges: SmallVec<[Range; 1]> = replaced
                    .iter()
                    .map(|&(a, _)| Range::point(tx.changes.map_pos(a, Assoc::Before)))
                    .collect();
                doc.commit(tx.with_selection(Selection::new(new_ranges, 0)));
                self.mode = Mode::Insert;
            }
            Operator::Indent | Operator::Dedent => {
                let indent_str = " ".repeat(self.tabstop);
                let slice = doc.text.slice(..);
                let len = slice.len_chars();
                let mut touched_lines = Vec::new();
                for &(a, b) in ranges {
                    let l1 = slice.char_to_line(a.min(len.saturating_sub(1)));
                    let end_idx = b.saturating_sub(1).max(a).min(len.saturating_sub(1));
                    let l2 = slice.char_to_line(end_idx);
                    for l in l1..=l2 {
                        touched_lines.push(l);
                    }
                }
                touched_lines.sort_unstable();
                touched_lines.dedup();

                let mut edits = Vec::new();
                for l in touched_lines {
                    let ls = slice.line_to_char(l);
                    let llen = movement::line_len_no_newline(slice, l);
                    if op == Operator::Indent {
                        if llen > 0 {
                            edits.push((ls, ls, Some(indent_str.clone())));
                        }
                    } else {
                        let mut remove = 0;
                        while remove < self.tabstop && remove < llen {
                            if slice.char(ls + remove) == ' ' {
                                remove += 1;
                            } else if slice.char(ls + remove) == '\t' && remove == 0 {
                                remove = 1;
                                break;
                            } else {
                                break;
                            }
                        }
                        if remove > 0 {
                            edits.push((ls, ls + remove, None));
                        }
                    }
                }
                if !edits.is_empty() {
                    let tx = Transaction::change(&doc.text, edits);
                    let starts = starts_after(&tx.changes);
                    doc.commit(tx.with_selection(starts));
                } else {
                    doc.selection = cursors;
                }
                let slice = doc.text.slice(..);
                doc.selection = doc
                    .selection
                    .clone()
                    .transform(|r| Range::point(movement::move_first_non_whitespace(slice, r.head)));
            }
            Operator::Lowercase
            | Operator::Uppercase
            | Operator::ToggleCase
            | Operator::Replace(_) => {
                let edits: Vec<_> = merge_overlapping(ranges)
                    .into_iter()
                    .map(|(a, b)| {
                        let orig = doc.text.slice(a..b).to_string();
                        let transformed = match op {
                            Operator::Lowercase => orig.to_lowercase(),
                            Operator::Uppercase => orig.to_uppercase(),
                            Operator::ToggleCase => orig
                                .chars()
                                .map(|ch| {
                                    if ch.is_lowercase() {
                                        ch.to_uppercase().to_string()
                                    } else {
                                        ch.to_lowercase().to_string()
                                    }
                                })
                                .collect(),
                            Operator::Replace(new) => orig
                                .chars()
                                .map(|ch| if movement::is_line_break(ch) { ch } else { new })
                                .collect(),
                            _ => orig,
                        };
                        (a, b, Some(transformed))
                    })
                    .collect();
                let tx = Transaction::change(&doc.text, edits);
                doc.commit(tx.with_selection(cursors));
                doc.selection = normal_cursors(doc.text.slice(..), &doc.selection);
            }
            Operator::Unsupported("!") => {
                // Vim asks for a shell command now. Its letters must not run as commands either.
                self.open_prompt(Mode::Command);
                self.prompt_buffer.push('!');
            }
            Operator::Unsupported(keys) => self.fail(effects, format!("{keys} is not supported yet")),
        }
    }

    fn delete_chars_at_cursors(
        &mut self,
        doc: &mut Document,
        count: usize,
        backward: bool,
        reg: Option<char>,
    ) {
        let slice = doc.text.slice(..);
        let len = slice.len_chars();
        let mut ranges = Vec::new();
        for r in doc.selection.iter() {
            let pos = r.cursor(slice);
            if len == 0 {
                continue;
            }
            let line = slice.char_to_line(pos.min(len.saturating_sub(1)));
            let line_start = slice.line_to_char(line);
            let line_end = movement::line_end_exclusive(slice, line);
            if backward {
                let s = pos.saturating_sub(count).max(line_start);
                if s < pos {
                    ranges.push((s, pos));
                }
            } else {
                let e = (pos + count).min(line_end);
                if pos < e {
                    ranges.push((pos, e));
                }
            }
        }
        if ranges.is_empty() {
            return;
        }
        let yanked: Vec<String> = ranges
            .iter()
            .map(|&(a, b)| doc.text.slice(a..b).to_string())
            .collect();
        self.registers
            .write(reg, RegisterContent::multi(yanked, false), false);
        let tx = Transaction::delete(&doc.text, ranges);
        let mapped = doc.selection.map(&tx.changes);
        doc.commit(tx.with_selection(mapped));
        let slice = doc.text.slice(..);
        doc.selection = doc.selection.clone().transform(|r| {
            Range::point(movement::clamp_normal_pos(slice, r.from()))
        });
    }

    fn toggle_case_at_cursors(&mut self, doc: &mut Document, count: usize) {
        let len = doc.text.len_chars();
        if len == 0 {
            return;
        }
        let edits: Vec<_> = doc
            .selection
            .iter()
            .filter_map(|r| {
                let pos = r.cursor(doc.text.slice(..));
                let line = doc.text.char_to_line(pos.min(len.saturating_sub(1)));
                let line_end = movement::line_end_exclusive(doc.text.slice(..), line);
                let end = (pos + count).min(line_end);
                if pos >= end {
                    return None;
                }
                let toggled: String = doc
                    .text
                    .slice(pos..end)
                    .chars()
                    .map(|ch| {
                        if ch.is_lowercase() {
                            ch.to_uppercase().to_string()
                        } else {
                            ch.to_lowercase().to_string()
                        }
                    })
                    .collect();
                Some((pos, end, Some(toggled)))
            })
            .collect();
        if !edits.is_empty() {
            let tx = Transaction::change(&doc.text, edits);
            let next_sel = doc.selection.clone().transform(|r| {
                Range::point(movement::move_horizontally(
                    doc.text.slice(..),
                    r.cursor(doc.text.slice(..)),
                    Direction::Forward,
                    count,
                    false,
                ))
            });
            doc.commit(tx.with_selection(next_sel));
        }
    }

    /// `J` and `gJ`: join the lines each selection spans, or `count` lines in Normal mode.
    /// `gJ` (`keep_whitespace`) neither removes indentation nor adds a space.
    fn join(&mut self, doc: &mut Document, keep_whitespace: bool) {
        let visual = self.mode.is_visual();
        let min_joins = if visual {
            1
        } else {
            self.pending.effective_count().max(2) - 1
        };
        let has_operator = self.pending.operator.is_some();
        self.pending.clear();
        if has_operator {
            self.failed = true;
            return;
        }

        if visual {
            self.forget_repeat();
            self.remember_visual(doc);
            if self.mode == Mode::VisualBlock {
                // A block has one range per line, but its lines are joined together.
                let ranges = doc.selection.ranges();
                let last = ranges[ranges.len() - 1];
                let end = last.to().max(last.from() + 1);
                doc.selection = Selection::single(ranges[0].from(), end);
            } else if self.mode == Mode::Visual {
                // What is selected leaves out an empty last line.
                doc.selection = self.visual_ends(doc).clamp(doc.text.len_chars());
            }
            self.mode = Mode::Normal;
            self.visual_shape = None;
        }

        let tx = Self::join_transaction(doc, min_joins, keep_whitespace);
        // Undo returns to the selection before the commit, so leave no visual range in it.
        Self::collapse_to_start(doc);
        let Some(tx) = tx else {
            self.failed = true;
            return;
        };
        if visual {
            if let Some(last) = &mut self.last_visual {
                last.ends = last.ends.map(&tx.changes);
            }
        } else {
            self.begin_repeat_recording();
            self.finish_repeat_recording();
        }
        doc.commit(tx);
        Self::collapse_to_start(doc);
    }

    fn collapse_to_start(doc: &mut Document) {
        let slice = doc.text.slice(..);
        doc.selection = doc
            .selection
            .clone()
            .transform(|r| Range::point(movement::clamp_normal_pos(slice, r.from())));
    }

    /// Join every line each selection spans, and at least `min_joins` line breaks from its
    /// first line. Each cursor ends up where its last line was attached. `None` if there is
    /// no line to join.
    fn join_transaction(
        doc: &Document,
        min_joins: usize,
        keep_whitespace: bool,
    ) -> Option<Transaction> {
        let slice = doc.text.slice(..);
        let last_pos = slice.len_chars().saturating_sub(1);
        let last_line = movement::effective_line_count(slice) - 1;
        // The lines of a selection that get the following line attached.
        let joined_lines = |r: &Range| {
            let first = slice.char_to_line(r.from().min(last_pos));
            let last_char = r.to().saturating_sub(1).max(r.from());
            let last = slice.char_to_line(last_char.min(last_pos));
            first..last.max(first + min_joins).min(last_line)
        };
        let mut lines: Vec<usize> = doc.selection.iter().flat_map(joined_lines).collect();
        lines.sort_unstable();
        lines.dedup();

        let last_char = |from: usize, to: usize| (from < to).then(|| slice.char(to - 1));
        let mut edits = Vec::new();
        let mut previous = None;
        // The last character of the part attached last, and whether all parts were empty.
        let mut tail = None;
        let mut all_empty = true;
        for line in lines {
            let eol = movement::line_end_exclusive(slice, line);
            if line == 0 || previous != Some(line - 1) {
                tail = last_char(slice.line_to_char(line), eol);
                all_empty = tail.is_none();
            }
            previous = Some(line);

            let mut start = slice.line_to_char(line + 1);
            let end = movement::line_end_exclusive(slice, line + 1);
            while !keep_whitespace && start < end && matches!(slice.char(start), ' ' | '\t') {
                start += 1;
            }
            // Like Vim, add no space after whitespace, before `)`, or if either side is empty.
            let add_space = !keep_whitespace
                && !all_empty
                && !matches!(tail, Some(' ' | '\t'))
                && start < end
                && slice.char(start) != ')';
            edits.push((eol, start, add_space.then(|| " ".to_string())));
            tail = last_char(start, end);
            all_empty &= tail.is_none();
        }
        if edits.is_empty() {
            return None;
        }

        let tx = Transaction::change(&doc.text, edits);
        let selection = doc.selection.clone().transform(|r| {
            let joined = joined_lines(&r);
            let pos = if joined.is_empty() {
                r.from()
            } else {
                movement::line_end_exclusive(slice, joined.end - 1)
            };
            Range::point(tx.changes.map_pos(pos, Assoc::Before))
        });
        Some(tx.with_selection(selection))
    }

    fn open_line(&mut self, doc: &mut Document, below: bool) {
        doc.begin_undo_group();
        let slice = doc.text.slice(..);
        let len = slice.len_chars();
        let mut edits = Vec::new();
        let mut cursor_targets = Vec::new();

        for r in doc.selection.iter() {
            let pos = r.cursor(slice);
            let line = if len == 0 {
                0
            } else {
                slice.char_to_line(pos.min(len.saturating_sub(1)))
            };
            let line_start = slice.line_to_char(line);
            let line_len = movement::line_len_no_newline(slice, line);
            let mut indent = String::new();
            for i in 0..line_len {
                let c = slice.char(line_start + i);
                if c == ' ' || c == '\t' {
                    indent.push(c);
                } else {
                    break;
                }
            }
            if below {
                let eol = line_start + line_len;
                let ins = format!("\n{indent}");
                cursor_targets.push((eol, ins.chars().count()));
                edits.push((eol, eol, Some(ins)));
            } else {
                let ins = format!("{indent}\n");
                let ind_len = indent.chars().count();
                cursor_targets.push((line_start, ind_len));
                edits.push((line_start, line_start, Some(ins)));
            }
        }

        let tx = Transaction::change(&doc.text, edits);
        let mut new_ranges: SmallVec<[Range; 1]> = SmallVec::new();
        for (orig_anchor, offset) in cursor_targets {
            let mapped = tx.changes.map_pos(orig_anchor, Assoc::Before);
            new_ranges.push(Range::point(mapped + offset));
        }
        doc.commit(tx.with_selection(Selection::new(new_ranges, 0)));
    }

    fn paste(&mut self, doc: &mut Document, reg: Option<char>, after: bool) {
        let Some(content) = self.registers.read(reg) else {
            return;
        };
        let slice = doc.text.slice(..);
        let len = slice.len_chars();

        let mut edits = Vec::new();
        for (idx, r) in doc.selection.iter().enumerate() {
            let pos = r.cursor(slice);
            let line = slice.char_to_line(pos.min(len.saturating_sub(1)));
            let at = match (content.linewise, after) {
                (true, true) if line + 1 < slice.len_lines() => slice.line_to_char(line + 1),
                (true, true) => len,
                (true, false) => slice.line_to_char(line),
                (false, true) => (pos + 1).min(movement::line_end_exclusive(slice, line)),
                (false, false) => pos,
            };
            edits.push((at, at, content.value_for_cursor(idx).to_string()));
        }
        Self::put(doc, edits, content.linewise);
    }

    /// Replace ranges with text from a register. Lines stay on lines of their own. The
    /// cursors go where Vim puts them: to the first of the new lines, or the last of the new
    /// characters.
    fn put(doc: &mut Document, edits: Vec<(usize, usize, String)>, linewise: bool) {
        let slice = doc.text.slice(..);
        let mut cursors = Vec::new();
        let edits: Vec<_> = edits
            .into_iter()
            .map(|(from, to, mut text)| {
                let mut offset = 0;
                if linewise {
                    if !text.ends_with('\n') {
                        text.push('\n');
                    }
                    let line = slice.char_to_line(from);
                    if from > slice.line_to_char(line) {
                        text.insert(0, '\n');
                        offset = 1;
                    }
                } else if !text.contains('\n') {
                    offset = text.chars().count().saturating_sub(1);
                }
                cursors.push((from, offset));
                (from, to, Some(text))
            })
            .collect();
        let tx = Transaction::change(&doc.text, edits);
        let cursors = cursors
            .into_iter()
            .map(|(from, offset)| Range::point(tx.changes.map_pos(from, Assoc::Before) + offset))
            .collect();
        let primary = doc.selection.primary_index();
        doc.commit(tx.with_selection(Selection::new(cursors, primary)));
        let slice = doc.text.slice(..);
        doc.selection = if linewise {
            let first = |r: Range| Range::point(movement::move_first_non_whitespace(slice, r.head));
            doc.selection.clone().transform(first)
        } else {
            normal_cursors(slice, &doc.selection)
        };
    }

    fn paste_over_visual(&mut self, doc: &mut Document, _effects: &mut Vec<EditorEffect>) {
        let reg = self.pending.register;
        let Some(content) = self.registers.read(reg) else {
            return;
        };
        let linewise = content.linewise || self.mode == Mode::VisualLine;
        let edits = doc
            .selection
            .iter()
            .enumerate()
            .map(|(idx, r)| (r.from(), r.to(), content.value_for_cursor(idx).to_string()))
            .collect();
        Self::put(doc, edits, linewise);
        self.forget_repeat();
        self.mode = Mode::Normal;
        self.visual_shape = None;
        self.pending.clear();
    }

    fn add_cursor_vertical(&mut self, doc: &mut Document, dir: Direction) {
        let slice = doc.text.slice(..);
        let selection = self.cursors(doc);
        let primary = selection.primary();
        let pos = primary.cursor(slice);
        let lines = if primary.is_empty() {
            1
        } else {
            // Below or above all lines of the selection.
            slice.char_to_line(primary.to() - 1) - slice.char_to_line(primary.from()) + 1
        };
        let line = slice.char_to_line(pos.min(slice.len_chars().saturating_sub(1)));
        let on_break = self.mode.is_visual() && pos == movement::line_end_exclusive(slice, line);
        let to_end = on_break && self.goal_col(doc, pos) == usize::MAX;
        let goal_col = to_end.then_some(usize::MAX);
        let (new_pos, _) = movement::move_vertically(slice, pos, dir, lines, goal_col, on_break);
        if slice.char_to_line(new_pos).abs_diff(slice.char_to_line(pos)) == lines {
            let shift = |pos| movement::move_vertically(slice, pos, dir, lines, None, false).0;
            let new_range = if primary.is_empty() {
                Range::point(new_pos)
            } else {
                inclusive_range(shift(anchor_char(primary)), new_pos)
            };
            let selection = selection.push(new_range);
            if to_end {
                self.goal_cols.1.push((new_pos, usize::MAX));
            }
            if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
                self.select_visual(doc, selection);
            } else {
                doc.selection = selection;
            }
        }
    }
}

/// `f`, `F`, `t` and `T`, or their repetition with `;` or `,`.
fn find_char(
    slice: RopeSlice,
    pos: usize,
    ch: char,
    dir: Direction,
    till: bool,
    repeat: bool,
    count: usize,
) -> Option<usize> {
    let find = |count| movement::find_char_on_line(slice, pos, ch, dir, till, count);
    match find(count) {
        // Like Vim, `;` after `t` goes on from the character it stopped at.
        Some(found) if found == pos && repeat && count == 1 => find(2),
        found => found,
    }
}

/// The character a Visual range was started on. A backward range stores its anchor one past it.
fn anchor_char(r: Range) -> usize {
    if r.head >= r.anchor {
        r.anchor
    } else {
        r.anchor - 1
    }
}

/// A Visual range that includes the characters under both its ends.
fn inclusive_range(anchor: usize, cursor: usize) -> Range {
    if cursor >= anchor {
        Range::new(anchor, cursor + 1)
    } else {
        Range::new(anchor + 1, cursor)
    }
}

/// What `r` selects in Visual mode: line breaks as a whole, but not the one at the end of the
/// text, which every line has to keep.
fn selected_text(slice: RopeSlice, r: Range) -> Range {
    let len = slice.len_chars();
    let (from, mut to) = (r.from().min(len), r.to().min(len));
    if from < to && to < len && slice.char(to - 1) == '\r' && slice.char(to) == '\n' {
        to += 1;
    }
    if to == len && len > 0 {
        to = movement::line_end_exclusive(slice, slice.char_to_line(len - 1)).max(from);
    }
    if r.head < r.anchor {
        Range::new(to, from)
    } else {
        Range::new(from, to)
    }
}

/// The whole lines from the one with `from` to the one with `to`.
fn lines_around(slice: RopeSlice, from: usize, to: usize) -> (usize, usize) {
    let range = Range::new(from, (to + 1).min(slice.len_chars()));
    let lines = whole_lines(slice, &Selection::single(range.anchor, range.head)).primary();
    (lines.from(), lines.to())
}

/// Put a cursor where each selected range starts. Undo brings back what a Visual mode selected.
fn leave_selection(doc: &mut Document) {
    let slice = doc.text.slice(..);
    doc.selection = doc.selection.clone().transform(|r| {
        Range::point(movement::clamp_normal_pos(slice, r.from()))
    });
}

/// The command `keys`, typed with `count` instead of the counts it had.
fn with_count(keys: &[KeyEvent], count: usize) -> Vec<KeyEvent> {
    fn skip_count(keys: &[KeyEvent]) -> &[KeyEvent] {
        let is_digit = |key: &KeyEvent, first: bool| {
            let plain = !key.ctrl && !key.alt;
            plain && matches!(key.code, KeyCode::Char('1'..='9')) || plain && !first && key.code == KeyCode::Char('0')
        };
        let digits = keys.iter().enumerate().take_while(|(i, key)| is_digit(key, *i == 0)).count();
        &keys[digits..]
    }
    let mut counted: Vec<KeyEvent> = count.to_string().chars().map(KeyEvent::char).collect();
    let mut rest = skip_count(keys);
    while rest.len() > 2 && rest[0] == KeyEvent::char('"') {
        counted.extend_from_slice(&rest[..2]);
        rest = skip_count(&rest[2..]);
    }
    let operator = match rest {
        [key, ..] if "dcy<>".chars().any(|c| *key == KeyEvent::char(c)) => 1,
        [g, key, ..] if *g == KeyEvent::char('g') && "uU~".chars().any(|c| *key == KeyEvent::char(c)) => 2,
        _ => 0,
    };
    if operator > 0 {
        counted.extend_from_slice(&rest[..operator]);
        rest = skip_count(&rest[operator..]);
    }
    counted.extend_from_slice(rest);
    counted
}

fn is_blank_line(slice: RopeSlice, line: usize) -> bool {
    slice.line(line).chars().all(char::is_whitespace)
}

/// Join the ranges that overlap, so that text which several cursors reach is replaced once.
fn merge_overlapping(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (from, to) in sorted {
        match merged.last_mut() {
            Some(last) if from < last.1 => last.1 = last.1.max(to),
            _ => merged.push((from, to)),
        }
    }
    merged
}

/// `cursors` moved to where they can be in Normal mode.
fn normal_cursors(slice: RopeSlice, cursors: &Selection) -> Selection {
    cursors.clone().transform(|r| Range::point(movement::clamp_normal_pos(slice, r.head)))
}

fn starts_of(ranges: &[(usize, usize)]) -> Selection {
    Selection::new(ranges.iter().map(|&(a, _)| Range::point(a)).collect(), 0)
}

/// The lines `selection` touches, each range keeping its direction.
fn whole_lines(slice: RopeSlice, selection: &Selection) -> Selection {
    let len = slice.len_chars();
    if len == 0 {
        return selection.clone().clamp(0);
    }
    selection.clone().transform(|r| {
        let l1 = slice.char_to_line(r.from().min(len - 1));
        let l2 = slice.char_to_line(r.to().saturating_sub(1).max(r.from()).min(len - 1));
        let s = slice.line_to_char(l1);
        let e = if l2 + 1 < slice.len_lines() {
            slice.line_to_char(l2 + 1)
        } else {
            len
        };
        if r.head < r.anchor {
            Range::new(e, s)
        } else {
            Range::new(s, e)
        }
    })
}

/// What `<C-v>` selects.
struct Block {
    anchor_line: usize,
    cursor_line: usize,
    /// Past the end of the line if that is too short.
    cursor_col: usize,
    /// The first column.
    left: usize,
    /// The column after the last one. `None` goes on to the end of every line.
    end: Option<usize>,
    /// Whether the cursor is on the left.
    backward: bool,
}

impl Block {
    fn lines(&self) -> std::ops::RangeInclusive<usize> {
        self.anchor_line.min(self.cursor_line)..=self.anchor_line.max(self.cursor_line)
    }

    /// The part of every line that is in the block. The primary one is on the cursor's line.
    /// Lines that end before the block have none. It is empty where the line ends right before
    /// the block: nothing is selected there, but text can be put there.
    fn rows(&self, slice: RopeSlice) -> Selection {
        let mut primary = 0;
        let mut rows = SmallVec::new();
        for line in self.lines() {
            let len = movement::line_len_no_newline(slice, line);
            if len < self.left {
                continue;
            }
            if line == self.cursor_line {
                primary = rows.len();
            }
            let start = slice.line_to_char(line);
            let (from, to) = (start + self.left, start + self.end.map_or(len, |end| end.min(len)));
            rows.push(if self.backward { Range::new(to, from) } else { Range::new(from, to) });
        }
        Selection::new(rows, primary)
    }
}

/// The rows of the selected block without those that end right before it. Empty lines stay.
fn rows_with_text(doc: &Document) -> Selection {
    let slice = doc.text.slice(..);
    let starts_line = |pos| slice.line_to_char(slice.char_to_line(pos)) == pos;
    let has_text = |r: &Range| !r.is_empty() || starts_line(r.head);
    let rows: SmallVec<[Range; 1]> = doc.selection.iter().copied().filter(has_text).collect();
    let primary = doc.selection.primary();
    let index = rows.iter().position(|r| *r == primary).unwrap_or(0);
    Selection::new(rows, index)
}

/// Translate a Vim `:s` replacement (`&`, `\1`, `\n`, literal `$`) into the template syntax
/// used by `regex::Captures::expand`.
fn vim_replacement_template(replacement: &str) -> String {
    let mut out = String::with_capacity(replacement.len());
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        match c {
            '$' => out.push_str("$$"),
            '&' => out.push_str("${0}"),
            '\\' => match chars.next() {
                Some(d) if d.is_ascii_digit() => {
                    out.push_str("${");
                    out.push(d);
                    out.push('}');
                }
                Some('n' | 'r') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('$') => out.push_str("$$"),
                Some(other) => out.push(other),
                None => out.push('\\'),
            },
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use velix_core::LanguageId;

    fn run(vim: &mut VimEngine, doc: &mut Document, keys: &str) -> Vec<EditorEffect> {
        let mut effects = Vec::new();
        for k in parse_key_sequence(keys) {
            effects.extend(vim.handle_key(doc, k));
        }
        effects
    }

    #[test]
    fn vim_verb_motion_and_grouped_undo() {
        let mut doc = Document::from_str(0, "let msg = \"old text\";\n", LanguageId::Rust);
        let mut vim = VimEngine::new();

        // Jump inside quotes with `f"`, then `ci"new value<Esc>`
        run(&mut vim, &mut doc, "f\"lci\"new value<Esc>");
        assert_eq!(doc.text.to_string(), "let msg = \"new value\";\n");
        assert_eq!(vim.mode, Mode::Normal);

        // Single `u` undoes the ENTIRE `ci"new value<Esc>` session!
        run(&mut vim, &mut doc, "u");
        assert_eq!(doc.text.to_string(), "let msg = \"old text\";\n");

        // `<C-r>` redoes it atomically!
        run(&mut vim, &mut doc, "<C-r>");
        assert_eq!(doc.text.to_string(), "let msg = \"new value\";\n");
    }

    #[test]
    fn helix_multicursor_with_vim_operators() {
        let mut doc = Document::from_str(0, "foo(1)\nfoo(2)\nfoo(3)\n", LanguageId::Rust);
        let mut vim = VimEngine::new();

        // Use `<C-n>` 3 times to select all 3 `foo` occurrences as native Helix cursors,
        // then Vim `c` to change ALL 3 simultaneously to `bar`!
        run(&mut vim, &mut doc, "<C-n><C-n><C-n>cbar<Esc>");
        assert_eq!(doc.text.to_string(), "bar(1)\nbar(2)\nbar(3)\n");
        assert_eq!(doc.selection.len(), 3);

        // Collapse cursors with `<A-,>`
        run(&mut vim, &mut doc, "<A-,>");
        assert_eq!(doc.selection.len(), 1);
    }

    #[test]
    fn helix_visual_regex_select_then_vim_change() {
        let mut doc = Document::from_str(0, "a = 10, b = 20, c = 30\n", LanguageId::PlainText);
        let mut vim = VimEngine::new();

        // Select line (`V`), press Helix `s` + `\d+<CR>`, then Vim `c99<Esc>`!
        run(&mut vim, &mut doc, "Vs\\d+<CR>c99<Esc>");
        assert_eq!(doc.text.to_string(), "a = 99, b = 99, c = 99\n");
    }

    #[test]
    fn treesitter_ast_text_object_delete_function() {
        let code = "fn first() {\n    let x = 1;\n}\n\nfn second() {\n    let y = 2;\n}\n";
        let mut doc = Document::from_str(0, code, LanguageId::Rust);
        let mut vim = VimEngine::new();

        // Move inside first function body and `daf` (delete around function)!
        run(&mut vim, &mut doc, "jdaf");
        assert!(!doc.text.to_string().contains("first"));
        assert!(doc.text.to_string().contains("second"));
    }

    #[test]
    fn dot_repeat_and_ex_substitute() {
        let mut doc = Document::from_str(0, "alpha\nbeta\ngamma\n", LanguageId::PlainText);
        let mut vim = VimEngine::new();

        // Delete first line with `dd`, then repeat with `.`
        run(&mut vim, &mut doc, "dd.");
        assert_eq!(doc.text.to_string(), "gamma\n");

        // Undo both, then run `:%s/a/A/g`
        run(&mut vim, &mut doc, "uu:%s/a/A/g<CR>");
        assert_eq!(doc.text.to_string(), "AlphA\nbetA\ngAmmA\n");
    }

    fn edit(text: &str, keys: &str) -> String {
        let mut doc = Document::from_str(0, text, LanguageId::PlainText);
        let mut vim = VimEngine::new();
        run(&mut vim, &mut doc, keys);
        doc.text.to_string()
    }

    #[test]
    fn dot_repeats_operator_motion_change() {
        assert_eq!(edit("one two three\n", "cwNEW<Esc>w."), "NEW NEW three\n");
    }

    #[test]
    fn dot_repeats_operator_with_find_motion() {
        assert_eq!(edit("a,b,c,d\n", "df,."), "c,d\n");
    }

    #[test]
    fn dot_repeats_the_original_count() {
        assert_eq!(edit("abcdefgh\n", "3x."), "gh\n");
    }

    #[test]
    fn dot_repeats_case_operator_on_text_object() {
        assert_eq!(edit("one two\n", "gUiww."), "ONE TWO\n");
    }

    #[test]
    fn dot_after_visual_edit_does_not_replay_an_older_command() {
        assert_eq!(edit("abc\ndef\nghi\n", "xVd."), "def\nghi\n");
    }

    #[test]
    fn replace_mode_advances_the_cursor() {
        assert_eq!(edit("hello\n", "Rxyz<Esc>"), "xyzlo\n");
    }

    #[test]
    fn replace_mode_works_with_multiple_cursors() {
        assert_eq!(edit("hello\nworld\n", "<A-j>Rxy<Esc>"), "xyllo\nxyrld\n");
    }

    #[test]
    fn backward_visual_selection_includes_the_anchor_char() {
        assert_eq!(edit("hello world\n", "wvbd"), "orld\n");
    }

    #[test]
    fn visual_line_extends_upward_over_every_line() {
        assert_eq!(edit("a\nb\nc\nd\n", "jjVkkd"), "d\n");
    }

    #[test]
    fn visual_line_can_reverse_direction() {
        assert_eq!(edit("a\nb\nc\nd\n", "jVkjjd"), "a\nd\n");
    }

    #[test]
    fn visual_join_joins_only_the_selected_lines() {
        assert_eq!(edit("a\nb\nc\n", "vjJ"), "a b\nc\n");
    }

    #[test]
    fn join_honours_count() {
        assert_eq!(edit("a\nb\nc\nd\n", "3J"), "a b c\nd\n");
    }

    /// Text and cursor after `keys`. The join tests expect what Vim 9.2 does (CRLF aside).
    fn edit_at(text: &str, keys: &str) -> (String, usize) {
        let (mut doc, mut vim) = doc_with(text);
        run(&mut vim, &mut doc, keys);
        assert_eq!(vim.mode, Mode::Normal, "{keys} on {text:?}");
        let cursor = doc.selection.primary().cursor(doc.text.slice(..));
        (doc.text.to_string(), cursor)
    }

    #[test]
    fn join_puts_a_space_only_where_vim_does() {
        for (text, keys, expected) in [
            ("a \nb\n", "VjJ", "a b\n"),
            ("a  \nb\n", "VjJ", "a  b\n"),
            ("a\t\nb\n", "VjJ", "a\tb\n"),
            ("f(\n  )\n", "VjJ", "f()\n"),
            ("a\n\nb\n", "VjjJ", "a b\n"),
            ("a\n\n\nb\n", "V3jJ", "a b\n"),
            ("a\n   \nb\n", "VjjJ", "a b\n"),
            ("a \n\nb\n", "VjjJ", "a  b\n"),
            ("a\n\n", "VjJ", "a\n"),
            ("\nb\n", "VjJ", "b\n"),
            ("\n\nb\n", "VjjJ", "b\n"),
            ("  \n  b\n", "VjJ", "  b\n"),
            ("foo\n  bar\n\tbaz\n", "VGJ", "foo bar baz\n"),
            ("a\n\u{3000}b\n", "VjJ", "a \u{3000}b\n"),
            ("a\r\nb\r\n", "VjJ", "a b\r\n"),
            ("a\nb", "VjJ", "a b"),
            ("a\n\n", "J", "a\n"),
        ] {
            assert_eq!(edit(text, keys), expected, "{keys} on {text:?}");
        }
    }

    #[test]
    fn join_leaves_the_cursor_where_the_last_line_was_attached() {
        for (text, keys, expected) in [
            ("a\nb\nc\n", "VjJ", ("a b\nc\n", 1)),
            ("a\nb\nc\nd\n", "jjVkJ", ("a\nb c\nd\n", 3)),
            ("foo\n  bar\n\tbaz\n", "VGJ", ("foo bar baz\n", 7)),
            ("f(\n  )\n", "VjJ", ("f()\n", 2)),
            ("a\n\n", "VjJ", ("a\n", 0)),
            ("a\nb\nc\nd\n", "3J", ("a b c\nd\n", 3)),
            ("a\nb\nc\nd\n", "J.", ("a b c\nd\n", 3)),
        ] {
            let expected = (expected.0.to_string(), expected.1);
            assert_eq!(edit_at(text, keys), expected, "{keys} on {text:?}");
        }
    }

    #[test]
    fn g_join_keeps_whitespace_and_adds_none() {
        for (text, keys, expected) in [
            ("foo\n  bar\n\tbaz\n", "VGgJ", ("foo  bar\tbaz\n", 8)),
            ("a\nb\nc\nd\n", "VgJ", ("ab\nc\nd\n", 1)),
            ("a \n)b\n", "VjgJ", ("a )b\n", 2)),
            ("a\n\nb\n", "VjjgJ", ("ab\n", 1)),
            ("a\nb\nc\nd\n", "gJ", ("ab\nc\nd\n", 1)),
            ("a\nb\nc\nd\n", "3gJ", ("abc\nd\n", 2)),
            ("a\nb\nc\nd\n", "gJ.", ("abc\nd\n", 2)),
        ] {
            let expected = (expected.0.to_string(), expected.1);
            assert_eq!(edit_at(text, keys), expected, "{keys} on {text:?}");
        }
    }

    #[test]
    fn block_join_joins_only_the_selected_lines() {
        for (text, keys, expected) in [
            ("hello\nworld\nx\ny\n", "<C-v>jlJ", ("hello world\nx\ny\n", 5)),
            ("hello\nworld\nx\ny\n", "<C-v>jgJ", ("helloworld\nx\ny\n", 5)),
            ("hello\n\nx\ny\n", "l<C-v>jjJ", ("hello x\ny\n", 5)),
            ("hello\nx\ny\nzz\n", "ll<C-v>jjJ", ("hello x y\nzz\n", 7)),
            ("a\nb\n\nc\n", "<C-v>jjJ", ("a b\nc\n", 2)),
        ] {
            let expected = (expected.0.to_string(), expected.1);
            assert_eq!(edit_at(text, keys), expected, "{keys} on {text:?}");
        }
    }

    #[test]
    fn join_applies_to_every_selection() {
        let (mut doc, mut vim) = doc_with("x1\na\nb\nx2\nc\nd\n");
        run(&mut vim, &mut doc, "VGsx\\d<CR>J");
        assert_eq!(doc.text.to_string(), "x1 a\nb\nx2 c\nd\n");
        let cursors: Vec<_> = doc.selection.iter().map(|r| r.head).collect();
        assert_eq!(cursors, [2, 9]);
    }

    #[test]
    fn visual_join_is_one_undo_step_and_can_be_reselected() {
        let text = "a\nb\nc\nd\n";
        assert_eq!(edit_at(text, "jVjJu"), (text.to_string(), 2));
        assert_eq!(edit("a\nb\nc\nd\n", "VjJgvd"), "c\nd\n");
        assert_eq!(edit("a\nb\nc\nd\n", "VJgvd"), "c\nd\n");
    }

    #[test]
    fn join_with_no_next_line_fails_and_changes_nothing() {
        for (text, keys) in [
            ("a\nb", "jVJ"),
            ("a\nb\n", "jVgJ"),
            ("a\nb\n", "jJ"),
            ("a\nb\n", "jgJ"),
            ("", "J"),
            ("a\nb\n", "dJ"),
            ("a\nb\n", "dgJ"),
        ] {
            let (mut doc, mut vim) = doc_with(text);
            run(&mut vim, &mut doc, keys);
            assert!(vim.take_failed(), "{keys} on {text:?} should fail");
            assert_eq!(doc.text.to_string(), text, "{keys}");
            assert_eq!(vim.mode, Mode::Normal, "{keys}");
        }
        let (mut doc, mut vim) = doc_with("a\nb\n");
        run(&mut vim, &mut doc, "VjJ");
        assert!(!vim.take_failed());
    }

    #[test]
    fn substitute_treats_dollar_as_literal() {
        assert_eq!(edit("foo\n", ":s/foo/$foo/<CR>"), "$foo\n");
    }

    #[test]
    fn substitute_unescapes_the_delimiter() {
        assert_eq!(edit("a/b\n", ":s/a\\/b/c\\/d/<CR>"), "c/d\n");
    }

    #[test]
    fn substitute_supports_vim_group_references() {
        assert_eq!(edit("ab\n", ":s/(a)(b)/\\2\\1&\\&/<CR>"), "baab&\n");
    }

    #[test]
    fn substitute_respects_context_around_the_match() {
        assert_eq!(edit("foobar foo\n", ":s/foo\\B/X/<CR>"), "Xbar foo\n");
    }

    /// Feed pseudo-random keys to the engine. A panic loses the user's unsaved work, and
    /// undoing everything must bring back the exact original text.
    #[test]
    fn random_keys_never_panic_and_undo_restores_the_text() {
        const TEXTS: [(&str, LanguageId); 5] = [
            ("", LanguageId::PlainText),
            ("no newline", LanguageId::PlainText),
            ("한글 텍스트\n\n  \tindented 🎉 line\n", LanguageId::PlainText),
            ("fn a(x: i32) {\n    b(\"s\", [1, 2]);\n}\n\nfn c() {}\n", LanguageId::Rust),
            ("\r\nwindows\r\nlines\r\n", LanguageId::PlainText),
        ];
        const KEYS: &str = "hjklwbeWBE0^$G%{}fFtT;,dcyxXsSrR~JiIaAoOpPvVu.nN*#/?:<>()[]gzm'`\"123459 qQ_é";
        let special = [
            KeyCode::Esc, KeyCode::Esc, KeyCode::Esc, KeyCode::Enter, KeyCode::Backspace,
            KeyCode::Delete, KeyCode::Tab, KeyCode::Left, KeyCode::Right, KeyCode::Up,
            KeyCode::Down, KeyCode::Home, KeyCode::End,
        ];
        let chars: Vec<char> = KEYS.chars().collect();
        let rounds: u64 = std::env::var("VELIX_FUZZ_ROUNDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100);

        for seed in 0..rounds {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = |bound: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % bound as u64) as usize
            };
            let (text, language) = TEXTS[next(TEXTS.len())];
            let mut doc = Document::from_str(0, text, language);
            let mut vim = VimEngine::new();
            let mut typed = Vec::new();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for _ in 0..60 {
                    let key = match next(10) {
                        0 | 1 => KeyEvent::special(special[next(special.len())]),
                        2 => KeyEvent::ctrl(['r', 'n', 'v', 'w', 'h', 'c'][next(6)]),
                        3 => KeyEvent::alt(['j', 'k', 'o', 'i', ','][next(5)]),
                        _ => KeyEvent::char(chars[next(chars.len())]),
                    };
                    typed.push(key);
                    vim.handle_key(&mut doc, key);
                }
                vim.handle_key(&mut doc, KeyEvent::special(KeyCode::Esc));
                while doc.undo() {}
                doc.text.to_string()
            }));
            match result {
                Ok(undone) => assert_eq!(undone, text, "seed {seed}, keys {typed:?}"),
                Err(_) => panic!("seed {seed} panicked on {text:?} after {typed:?}"),
            }
        }
    }

    #[derive(Default)]
    struct FakeState {
        text: Option<String>,
        broken: bool,
    }

    /// Stands in for the system clipboard so tests never touch the real one.
    #[derive(Default, Clone)]
    struct FakeClipboard(std::rc::Rc<std::cell::RefCell<FakeState>>);

    impl FakeClipboard {
        fn text(&self) -> Option<String> {
            self.0.borrow().text.clone()
        }

        fn copy_elsewhere(&self, text: &str) {
            self.0.borrow_mut().text = Some(text.to_string());
        }
    }

    impl crate::registers::Clipboard for FakeClipboard {
        fn get(&mut self) -> Result<Option<String>, String> {
            let state = self.0.borrow();
            if state.broken { Err("no display".into()) } else { Ok(state.text.clone()) }
        }

        fn set(&mut self, text: &str) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            if state.broken {
                return Err("no display".into());
            }
            state.text = Some(text.to_string());
            Ok(())
        }
    }

    fn with_clipboard(text: &str) -> (Document, VimEngine, FakeClipboard) {
        let doc = Document::from_str(0, text, LanguageId::PlainText);
        let mut vim = VimEngine::new();
        let clip = FakeClipboard::default();
        vim.registers.set_clipboard(Box::new(clip.clone()));
        (doc, vim, clip)
    }

    #[test]
    fn plus_and_star_share_the_system_clipboard() {
        let (mut doc, mut vim, clip) = with_clipboard("한글 one\ntwo\n");
        run(&mut vim, &mut doc, "\"+yy");
        assert_eq!(clip.text().as_deref(), Some("한글 one\n"));
        run(&mut vim, &mut doc, "j\"*p");
        assert_eq!(doc.text.to_string(), "한글 one\ntwo\n한글 one\n");
        run(&mut vim, &mut doc, "gg\"+yw");
        assert_eq!(clip.text().as_deref(), Some("한글 "));
    }

    #[test]
    fn text_copied_elsewhere_is_linewise_only_if_it_ends_a_line() {
        let (mut doc, mut vim, clip) = with_clipboard("ab\n");
        run(&mut vim, &mut doc, "\"+yy");
        clip.copy_elsewhere("X");
        run(&mut vim, &mut doc, "\"+p");
        assert_eq!(doc.text.to_string(), "aXb\n");
        clip.copy_elsewhere("L1\r\nL2\r\n");
        run(&mut vim, &mut doc, "\"+p");
        assert_eq!(doc.text.to_string(), "aXb\nL1\nL2\n");
    }

    #[test]
    fn clipboard_keeps_one_value_per_cursor() {
        let (mut doc, mut vim, clip) = with_clipboard("aa\nbb\n");
        run(&mut vim, &mut doc, "<A-j>\"+yiw");
        assert_eq!(clip.text().as_deref(), Some("aa\nbb"));
        run(&mut vim, &mut doc, "\"+P");
        assert_eq!(doc.text.to_string(), "aaaa\nbbbb\n");
    }

    #[test]
    fn a_last_line_without_newline_is_copied_as_a_whole_line() {
        let (mut doc, mut vim, clip) = with_clipboard("ab");
        run(&mut vim, &mut doc, "\"+yy");
        assert_eq!(clip.text().as_deref(), Some("ab\n"));
        run(&mut vim, &mut doc, "\"+p");
        assert_eq!(doc.text.to_string(), "ab\nab\n");
    }

    #[test]
    fn a_clipboard_without_text_pastes_nothing() {
        let (mut doc, mut vim, clip) = with_clipboard("ab\n");
        run(&mut vim, &mut doc, "\"+yy");
        clip.0.borrow_mut().text = None;
        run(&mut vim, &mut doc, "\"+p");
        assert_eq!(doc.text.to_string(), "ab\n");
    }

    #[test]
    fn a_broken_clipboard_still_works_as_a_register_and_is_reported() {
        let (mut doc, mut vim, clip) = with_clipboard("ab\n");
        clip.0.borrow_mut().broken = true;
        let effects = run(&mut vim, &mut doc, "\"+yy");
        assert!(
            matches!(effects.last(), Some(EditorEffect::StatusMessage(m)) if m.contains("no display")),
            "{effects:?}"
        );
        run(&mut vim, &mut doc, "\"+p");
        assert_eq!(doc.text.to_string(), "ab\nab\n");
    }

    #[test]
    fn plain_yank_uses_the_clipboard_by_default_and_can_be_disabled() {
        let (mut doc, mut vim, clip) = with_clipboard("ab\ncd\n");
        run(&mut vim, &mut doc, "yy");
        assert_eq!(clip.text().as_deref(), Some("ab\n"));

        clip.copy_elsewhere("new\n");
        run(&mut vim, &mut doc, "p");
        assert_eq!(doc.text.to_string(), "ab\nnew\ncd\n");
        run(&mut vim, &mut doc, "gg\"_dd");
        assert_eq!(clip.text().as_deref(), Some("new\n"), "black hole stays private");

        run(&mut vim, &mut doc, ":set clipboard=<CR>dd");
        assert_eq!(clip.text().as_deref(), Some("new\n"));

        run(&mut vim, &mut doc, ":set clipboard=unnamedplus<CR>yy");
        assert_eq!(clip.text().as_deref(), Some("cd\n"));
    }

    #[test]
    fn join_then_yank_syncs_joined_text_without_internal_linefeeds() {
        let (mut doc, mut vim, clip) = with_clipboard("first\nsecond\nthird\n");
        clip.copy_elsewhere("first\nsecond\nthird\n");
        run(&mut vim, &mut doc, "ggVGJyy");
        assert_eq!(doc.text.to_string(), "first second third\n");
        assert_eq!(clip.text().as_deref(), Some("first second third\n"));

        // Character-wise yank of the joined line has no linefeed at all.
        run(&mut vim, &mut doc, "0y$");
        assert_eq!(clip.text().as_deref(), Some("first second third"));
    }

    #[test]
    fn join_removes_unicode_line_separators_and_visual_y_yanks_all_selected_lines() {
        let (mut doc, mut vim, clip) = with_clipboard("hello\u{2028}world\u{2028}done\n");
        run(&mut vim, &mut doc, "ggVGJ0y$");
        assert_eq!(doc.text.to_string(), "hello world done\n");
        assert_eq!(clip.text().as_deref(), Some("hello world done"));

        let (mut doc, mut vim, clip) = with_clipboard("one\ntwo\nthree\n");
        run(&mut vim, &mut doc, "vjY");
        assert_eq!(vim.mode, Mode::Normal);
        assert_eq!(clip.text().as_deref(), Some("one\ntwo\n"));
    }

    fn doc_with(text: &str) -> (Document, VimEngine) {
        (
            Document::from_str(0, text, LanguageId::PlainText),
            VimEngine::new(),
        )
    }

    #[test]
    fn paste_in_insert_mode_is_literal() {
        let (mut doc, mut vim) = doc_with("  x\n");
        run(&mut vim, &mut doc, "A");
        vim.handle_paste(&mut doc, "{\r    a\r\n\tb\n}");
        assert_eq!(doc.text.to_string(), "  x{\n    a\n\tb\n}\n");
        assert_eq!(vim.mode, Mode::Insert);
        run(&mut vim, &mut doc, "!<Esc>u");
        assert_eq!(doc.text.to_string(), "  x\n");
    }

    #[test]
    fn paste_in_normal_mode_inserts_instead_of_running_commands() {
        let (mut doc, mut vim) = doc_with("ab\ncd\n");
        run(&mut vim, &mut doc, "l");
        vim.handle_paste(&mut doc, "dd:q");
        assert_eq!(doc.text.to_string(), "add:qb\ncd\n");
        assert_eq!(vim.mode, Mode::Normal);
        run(&mut vim, &mut doc, "u");
        assert_eq!(doc.text.to_string(), "ab\ncd\n");
    }

    #[test]
    fn paste_cancels_a_half_typed_command() {
        let (mut doc, mut vim) = doc_with("ab cd\n");
        run(&mut vim, &mut doc, "d");
        vim.handle_paste(&mut doc, "w");
        assert_eq!(doc.text.to_string(), "wab cd\n");
    }

    #[test]
    fn paste_can_be_repeated_with_its_line_breaks() {
        let (mut doc, mut vim) = doc_with("  x\n");
        run(&mut vim, &mut doc, "$");
        vim.handle_paste(&mut doc, "a\nb");
        run(&mut vim, &mut doc, ".");
        assert_eq!(doc.text.to_string(), "  a\na\nbbx\n");
    }

    #[test]
    fn paste_over_a_selection_replaces_it_and_keeps_the_register() {
        let (mut doc, mut vim) = doc_with("one two\nkept\n");
        run(&mut vim, &mut doc, "jyygg");
        run(&mut vim, &mut doc, "viw");
        vim.handle_paste(&mut doc, "1");
        assert_eq!(doc.text.to_string(), "1 two\nkept\n");
        run(&mut vim, &mut doc, "p");
        assert_eq!(doc.text.to_string(), "1 two\nkept\nkept\n");

        let (mut doc, mut vim) = doc_with("a\nb\nc\n");
        run(&mut vim, &mut doc, "V");
        vim.handle_paste(&mut doc, "X");
        assert_eq!(doc.text.to_string(), "X\nb\nc\n");
    }

    #[test]
    fn paste_into_a_prompt_takes_one_line_and_does_not_run_it() {
        let (mut doc, mut vim) = doc_with("a\n");
        run(&mut vim, &mut doc, ":");
        let effects = vim.handle_paste(&mut doc, "q!\nw\n");
        assert_eq!(vim.prompt_buffer, "q!");
        assert_eq!(vim.mode, Mode::Command);
        assert!(effects.is_empty());
    }

    #[test]
    fn changing_whole_visual_lines_keeps_the_line_break() {
        let (mut doc, mut vim) = doc_with("a\nb\nc\n");
        run(&mut vim, &mut doc, "VjcX<Esc>");
        assert_eq!(doc.text.to_string(), "X\nc\n");
        let (mut doc, mut vim) = doc_with("a\nb");
        run(&mut vim, &mut doc, "jVcX<Esc>");
        assert_eq!(doc.text.to_string(), "a\nX");
    }

    fn register_text(vim: &mut VimEngine, reg: char) -> Option<String> {
        vim.registers.read(Some(reg)).map(|c| c.values.concat())
    }

    #[test]
    fn a_macro_is_recorded_into_an_ordinary_register() {
        let (mut doc, mut vim) = doc_with("one two three\n");
        run(&mut vim, &mut doc, "qa");
        assert_eq!(vim.recording_register(), Some('a'));
        run(&mut vim, &mut doc, "dwq");
        assert_eq!(vim.recording_register(), None);
        assert_eq!(register_text(&mut vim, 'a').as_deref(), Some("dw"));
        assert_eq!(register_text(&mut vim, '"').as_deref(), Some("one "), "`p` is unaffected");

        run(&mut vim, &mut doc, "qAxq");
        assert_eq!(register_text(&mut vim, 'a').as_deref(), Some("dwx"));
        run(&mut vim, &mut doc, "\"aP");
        assert_eq!(doc.text.to_string(), "dwxwo three\n");
    }

    #[test]
    fn recording_keeps_what_was_typed() {
        let (mut doc, mut vim) = doc_with("ab<q\nab<q\n");
        run(&mut vim, &mut doc, "qaA<lt>q<Esc>q");
        assert_eq!(register_text(&mut vim, 'a').as_deref(), Some("A<lt>q<Esc>"));
        run(&mut vim, &mut doc, "0qb.fqq");
        assert_eq!(register_text(&mut vim, 'b').as_deref(), Some(".fq"), "neither expanded nor cut");
        run(&mut vim, &mut doc, "qci");
        vim.handle_paste(&mut doc, "x\ny");
        run(&mut vim, &mut doc, "<Esc>q");
        assert_eq!(register_text(&mut vim, 'c').as_deref(), Some("ix<NL>y<Esc>"));
        run(&mut vim, &mut doc, "qcq");
        assert_eq!(register_text(&mut vim, 'c').as_deref(), Some(""), "`qcq` empties it");
    }

    #[test]
    fn playing_hands_the_keys_to_the_frontend() {
        let (mut doc, mut vim) = doc_with("one two\n");
        let play = |keys: &str, count| {
            vec![EditorEffect::PlayMacro { keys: parse_key_sequence(keys), count }]
        };
        run(&mut vim, &mut doc, "qaxq");
        assert_eq!(run(&mut vim, &mut doc, "3@a"), play("x", 3));
        assert_eq!(run(&mut vim, &mut doc, "@@"), play("x", 1));

        // Text yanked from the buffer works too, with its line break as Enter.
        let (mut doc, mut vim) = doc_with(":s/a/b/\n");
        run(&mut vim, &mut doc, "\"byy");
        assert_eq!(run(&mut vim, &mut doc, "@b"), play(":s/a/b/<CR>", 1));

        let effects = run(&mut vim, &mut doc, "@z");
        assert!(matches!(&effects[..], [EditorEffect::StatusMessage(_)]), "{effects:?}");
        assert!(vim.take_failed());
    }

    #[test]
    fn commands_that_get_nowhere_report_failure() {
        let failed = |text: &str, keys: &str| {
            let (mut doc, mut vim) = doc_with(text);
            run(&mut vim, &mut doc, keys);
            vim.take_failed()
        };
        let text = "ab (c\n\nlast one\n";
        for keys in [
            "Gj", "k", "h", "$l", "G$w", "G$e", "b", "fz", "tz", ";", "%", "'z", "/zzz<CR>", "Gdj",
            "dk", "dfz", "d%", "ci\"", "vi\"", "G$vll", ":s/zz/y/<CR>", ":nosuch<CR>", "dz",
        ] {
            assert!(failed(text, keys), "{keys} should fail");
        }
        for keys in [
            "j", "G", "gg", "0", "^", "G$", "jx", "jD", "fb", "tb", "G$x", "G$dw", "/last<CR>", "u",
            "<Esc>", "dd", "ciw", "Gdk", "G$wfzggj", "G$vl",
        ] {
            assert!(!failed(text, keys), "{keys} should succeed");
        }
    }

    #[test]
    fn a_failed_vertical_motion_deletes_nothing() {
        let (mut doc, mut vim) = doc_with("a\nb\n");
        run(&mut vim, &mut doc, "Gdj");
        assert_eq!(doc.text.to_string(), "a\nb\n");
        run(&mut vim, &mut doc, "ggdk");
        assert_eq!(doc.text.to_string(), "a\nb\n");
        run(&mut vim, &mut doc, "dj");
        assert_eq!(doc.text.to_string(), "");
    }

    #[test]
    fn dot_repeat_stops_when_its_motion_fails() {
        let (mut doc, mut vim) = doc_with("ab)\nword\n");
        run(&mut vim, &mut doc, "ct)foo<Esc>j0.");
        assert_eq!(doc.text.to_string(), "foo)\nword\n");
        assert_eq!(vim.mode, Mode::Normal);
    }
}
