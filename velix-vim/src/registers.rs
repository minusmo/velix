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

#[derive(Debug, Default, Clone)]
pub struct Registers {
    map: HashMap<char, RegisterContent>,
}

impl Registers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store yanked/deleted content into the specified register (or `"` default).
    /// Also updates `"0` on yanks and ignores writes to the black-hole register `"_`.
    pub fn write(&mut self, reg: Option<char>, content: RegisterContent, is_yank: bool) {
        let target = reg.unwrap_or('"');
        if target == '_' {
            return;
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

    pub fn read(&self, reg: Option<char>) -> Option<&RegisterContent> {
        let target = reg.unwrap_or('"').to_ascii_lowercase();
        if target == '_' {
            return None;
        }
        self.map.get(&target)
    }
}
