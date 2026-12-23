use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use ropey::Rope;
use serde::{Deserialize, Serialize};

use crate::history::History;
use crate::selection::Selection;
use crate::syntax::{LanguageId, Syntax};
use crate::transaction::{Assoc, Transaction};

pub type DocumentId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
    Hint,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub source: Option<String>,
}

/// A buffer backed by a `ropey::Rope`, multi-cursor `Selection`, revision-tree `History`,
/// incremental Tree-sitter `Syntax`, marks, and LSP diagnostics.
pub struct Document {
    pub id: DocumentId,
    pub path: Option<PathBuf>,
    pub text: Rope,
    pub selection: Selection,
    pub history: History,
    pub saved_revision: usize,
    pub syntax: Option<Syntax>,
    pub language: LanguageId,
    pub marks: HashMap<char, usize>,
    pub diagnostics: Vec<Diagnostic>,
    pub version: i32,
}

impl Document {
    pub fn empty(id: DocumentId) -> Self {
        Self {
            id,
            path: None,
            text: Rope::new(),
            selection: Selection::point(0),
            history: History::new(),
            saved_revision: 0,
            syntax: None,
            language: LanguageId::PlainText,
            marks: HashMap::new(),
            diagnostics: Vec::new(),
            version: 0,
        }
    }

    pub fn from_str(id: DocumentId, content: &str, language: LanguageId) -> Self {
        let text = Rope::from_str(content);
        let syntax = Syntax::new(language, &text);
        Self {
            id,
            path: None,
            text,
            selection: Selection::point(0),
            history: History::new(),
            saved_revision: 0,
            syntax,
            language,
            marks: HashMap::new(),
            diagnostics: Vec::new(),
            version: 0,
        }
    }

    pub fn open(id: DocumentId, path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let content = if path.exists() {
            fs::read_to_string(&path)?
        } else {
            String::new()
        };
        let language = LanguageId::from_path(&path);
        let text = Rope::from_str(&content);
        let syntax = Syntax::new(language, &text);
        Ok(Self {
            id,
            path: Some(path),
            text,
            selection: Selection::point(0),
            history: History::new(),
            saved_revision: 0,
            syntax,
            language,
            marks: HashMap::new(),
            diagnostics: Vec::new(),
            version: 0,
        })
    }

    pub fn save(&mut self, path_override: Option<PathBuf>) -> Result<PathBuf> {
        if let Some(p) = path_override {
            let new_lang = LanguageId::from_path(&p);
            if new_lang != self.language {
                self.language = new_lang;
                self.syntax = Syntax::new(new_lang, &self.text);
            }
            self.path = Some(p);
        }
        let target = self
            .path
            .clone()
            .ok_or_else(|| anyhow::anyhow!("No file name (use :w <filename>)"))?;
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&target, self.text.to_string())?;
        self.saved_revision = self.history.current_revision();
        Ok(target)
    }

    pub fn is_modified(&self) -> bool {
        self.history.current_revision() != self.saved_revision
    }

    pub fn display_name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.display().to_string()),
            None => "[No Name]".to_string(),
        }
    }

    /// Apply a transaction to this document WITHOUT recording it in undo history
    /// (used internally by undo/redo and commit).
    pub fn apply_raw(&mut self, tx: &Transaction) -> bool {
        if tx.changes.is_empty() {
            if let Some(sel) = &tx.selection {
                self.selection = sel.clone().clamp(self.text.len_chars());
            }
            return false;
        }

        let old_text = self.text.clone();
        if tx.apply(&mut self.text).is_err() {
            return false;
        }

        // Update marks via ChangeSet position mapping
        for pos in self.marks.values_mut() {
            *pos = tx.changes.map_pos(*pos, Assoc::After);
        }

        // Update selection
        self.selection = if let Some(sel) = &tx.selection {
            sel.clone().clamp(self.text.len_chars())
        } else {
            self.selection.map(&tx.changes).clamp(self.text.len_chars())
        };

        // Incremental Tree-sitter reparse
        if let Some(syntax) = self.syntax.as_mut() {
            syntax.update(&old_text, &self.text, &tx.changes);
        }

        self.version += 1;
        true
    }

    /// Apply a transaction AND commit it as a new revision in the undo tree.
    pub fn commit(&mut self, tx: Transaction) -> bool {
        if tx.changes.is_empty() {
            if let Some(sel) = tx.selection {
                self.selection = sel.clamp(self.text.len_chars());
            }
            return false;
        }
        let original = self.text.clone();
        let prev_sel = self.selection.clone();
        if self.apply_raw(&tx) {
            self.history.commit_revision(tx, &original, &prev_sel);
            true
        } else {
            false
        }
    }

    pub fn begin_undo_group(&mut self) {
        self.history.begin_group();
    }

    pub fn end_undo_group(&mut self) {
        self.history.end_group();
    }

    pub fn undo(&mut self) -> bool {
        let txs = self.history.undo_group();
        if txs.is_empty() {
            return false;
        }
        for inv in txs {
            self.apply_raw(&inv);
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        let txs = self.history.redo_group();
        if txs.is_empty() {
            return false;
        }
        for tx in txs {
            self.apply_raw(&tx);
        }
        true
    }

    pub fn diagnostic_counts(&self) -> (usize, usize) {
        let mut errors = 0;
        let mut warnings = 0;
        for d in &self.diagnostics {
            match d.severity {
                DiagnosticSeverity::Error => errors += 1,
                DiagnosticSeverity::Warning => warnings += 1,
                _ => {}
            }
        }
        (errors, warnings)
    }
}
