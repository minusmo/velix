use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterContent {
    /// One entry per cursor (Helix multi-cursor register design).
    pub values: Vec<String>,
    pub linewise: bool,
}

impl RegisterContent {
    pub fn single(text: String, linewise: bool) -> Self {
        Self {
            values: vec![text],
            linewise,
        }
    }

    pub fn multi(values: Vec<String>, linewise: bool) -> Self {
        Self { values, linewise }
    }

    /// The form other programs see: whole lines always end with a newline.
    fn to_clipboard_text(&self) -> String {
        if !self.linewise {
            return self.values.join("\n");
        }
        let mut out = String::new();
        for v in &self.values {
            out.push_str(v);
            if !v.ends_with('\n') {
                out.push('\n');
            }
        }
        out
    }

    pub fn value_for_cursor(&self, cursor_idx: usize) -> &str {
        if self.values.is_empty() {
            ""
        } else if self.values.len() == 1 {
            &self.values[0]
        } else {
            self.values
                .get(cursor_idx)
                .map(|s| s.as_str())
                .unwrap_or_else(|| self.values.last().map(|s| s.as_str()).unwrap_or(""))
        }
    }
}

/// Access to the system clipboard, provided by the frontend.
pub trait Clipboard {
    /// `Ok(None)` means the clipboard holds something other than text, or nothing.
    fn get(&mut self) -> Result<Option<String>, String>;
    fn set(&mut self, text: &str) -> Result<(), String>;
}

pub struct Registers {
    map: HashMap<char, RegisterContent>,
    clipboard: Option<Box<dyn Clipboard>>,
    /// `:set clipboard=unnamedplus`: use the clipboard when no register is given (enabled by default).
    pub unnamed_clipboard: bool,
    clipboard_error: Option<String>,
}

impl Default for Registers {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            clipboard: None,
            unnamed_clipboard: true,
            clipboard_error: None,
        }
    }
}

impl Registers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.clipboard = Some(clipboard);
    }

    /// Whether accessing `reg` interacts with the system clipboard.
    pub fn targets_clipboard(&self, reg: Option<char>) -> bool {
        self.clipboard.is_some() && self.target(reg) == '+'
    }

    /// The latest clipboard failure that has not been reported yet.
    pub fn take_error(&mut self) -> Option<String> {
        self.clipboard_error.take()
    }

    /// Resolve the register to use: `"*` is the same clipboard as `"+`.
    fn target(&self, reg: Option<char>) -> char {
        match reg {
            Some('*') => '+',
            Some(c) => c,
            None if self.unnamed_clipboard => '+',
            None => '"',
        }
    }

    /// Store yanked/deleted content into the specified register (or `"` default).
    /// Also updates `"0` on yanks and ignores writes to the black-hole register `"_`.
    pub fn write(&mut self, reg: Option<char>, content: RegisterContent, is_yank: bool) {
        let target = self.target(reg);
        if target == '_' {
            return;
        }
        if target == '+' {
            if let Some(clipboard) = &mut self.clipboard {
                self.clipboard_error = clipboard.set(&content.to_clipboard_text()).err();
            }
        }
        if target.is_ascii_uppercase() {
            // Vim uppercase register appends to the lowercase register!
            let lower = target.to_ascii_lowercase();
            let entry = self.map.entry(lower).or_insert_with(|| RegisterContent {
                values: vec![String::new()],
                linewise: content.linewise,
            });
            if let Some(first) = entry.values.first_mut() {
                for v in &content.values {
                    first.push_str(v);
                }
            }
            self.map.insert('"', content);
            return;
        }

        if is_yank && reg.is_none() {
            self.map.insert('0', content.clone());
        }
        self.map.insert(target, content.clone());
        if target != '"' {
            self.map.insert('"', content);
        }
    }

    /// Store a recorded macro. Unlike a yank it leaves the unnamed register alone;
    /// an uppercase register appends.
    pub fn write_macro(&mut self, reg: char, keys: &str) {
        let lower = reg.to_ascii_lowercase();
        let mut text = match self.map.get(&lower) {
            Some(old) if reg.is_ascii_uppercase() => old.values.join("\n"),
            _ => String::new(),
        };
        text.push_str(keys);
        self.map.insert(lower, RegisterContent::single(text, false));
    }

    pub fn read(&mut self, reg: Option<char>) -> Option<RegisterContent> {
        let target = self.target(reg).to_ascii_lowercase();
        if target == '_' {
            return None;
        }
        if target == '+' {
            if let Some(clipboard) = &mut self.clipboard {
                match clipboard.get() {
                    Ok(text) => {
                        return self.clipboard_content(text?.replace("\r\n", "\n").replace('\r', "\n"))
                    }
                    Err(e) => self.clipboard_error = Some(e),
                }
            }
        }
        self.map.get(&target).cloned()
    }

    fn clipboard_content(&self, text: String) -> Option<RegisterContent> {
        // Our own copy still knows its cursors and whether it was whole lines.
        if let Some(own) = self.map.get(&'+').filter(|c| c.to_clipboard_text() == text) {
            return Some(own.clone());
        }
        let linewise = text.ends_with('\n');
        Some(RegisterContent::single(text, linewise))
    }
}
