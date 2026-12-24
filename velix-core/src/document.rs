use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::Hasher;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use ropey::Rope;
use serde::{Deserialize, Serialize};
use similar::{capture_diff_slices_deadline, Algorithm, DiffTag};

use crate::history::History;
use crate::movement;
use crate::selection::{Range, Selection};
use crate::syntax::{LanguageId, Syntax};
use crate::transaction::{Assoc, Transaction};

pub type DocumentId = usize;

/// Past this, a reload falls back to a coarser (still correct) diff.
const RELOAD_DIFF_BUDGET: Duration = Duration::from_millis(200);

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

/// How the file on disk relates to the content this buffer was last read from or written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskStatus {
    Unchanged,
    Changed,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileMeta {
    modified: Option<SystemTime>,
    len: u64,
}

impl FileMeta {
    /// `Ok(None)` means the file does not exist.
    fn read(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(m) => Ok(Some(Self {
                modified: m.modified().ok(),
                len: m.len(),
            })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[derive(Debug, Clone)]
struct DiskState {
    /// Metadata seen by the latest check. The content is only read again when this differs.
    meta: Option<FileMeta>,
    /// Hash of the content the buffer is based on; `None` if there was no file.
    base_hash: Option<u64>,
    status: DiskStatus,
    /// The two latest checks saw the same file, so nobody is halfway through writing it.
    settled: bool,
}

impl DiskState {
    fn no_file() -> Self {
        Self::synced(None, None)
    }

    fn synced(meta: Option<FileMeta>, content: Option<&[u8]>) -> Self {
        Self {
            meta,
            base_hash: content.map(hash_bytes),
            status: DiskStatus::Unchanged,
            settled: true,
        }
    }
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    h.write(bytes);
    h.finish()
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
    disk: DiskState,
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
            disk: DiskState::no_file(),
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
            disk: DiskState::no_file(),
        }
    }

    pub fn open(id: DocumentId, path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        // Metadata first: a write that lands in between is then noticed by the next check.
        let meta = FileMeta::read(&path)?;
        let content = match meta {
            Some(_) => fs::read_to_string(&path)?,
            None => String::new(),
        };
        let disk = DiskState::synced(meta, meta.map(|_| content.as_bytes()));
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
            disk,
        })
    }

    pub fn save(&mut self, path_override: Option<PathBuf>) -> Result<PathBuf> {
        let target = path_override
            .or_else(|| self.path.clone())
            .ok_or_else(|| anyhow::anyhow!("No file name (use :w <filename>)"))?;
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let content = self.text.to_string();
        fs::write(&target, &content)?;
        let meta = FileMeta::read(&target).unwrap_or(None);
        self.disk = DiskState::synced(meta, Some(content.as_bytes()));
        self.saved_revision = self.history.current_revision();

        let new_lang = LanguageId::from_path(&target);
        if new_lang != self.language {
            self.language = new_lang;
            self.syntax = Syntax::new(new_lang, &self.text);
        }
        self.path = Some(target.clone());
        Ok(target)
    }

    /// Result of the latest `check_disk`, without touching the disk.
    pub fn disk_status(&self) -> DiskStatus {
        self.disk.status
    }

    /// Whether the two latest checks saw the same file.
    pub fn disk_settled(&self) -> bool {
        self.disk.settled
    }

    /// Compare the file on disk with what this buffer is based on.
    pub fn check_disk(&mut self) -> DiskStatus {
        let Some(path) = &self.path else {
            return DiskStatus::Unchanged;
        };
        let Ok(meta) = FileMeta::read(path) else {
            return self.disk.status;
        };
        if meta == self.disk.meta {
            self.disk.settled = true;
            return self.disk.status;
        }
        self.disk.meta = meta;
        self.disk.settled = false;
        self.disk.status = if meta.is_some() {
            let on_disk = fs::read(path).ok().map(|bytes| hash_bytes(&bytes));
            if on_disk.is_some() && on_disk == self.disk.base_hash {
                DiskStatus::Unchanged
            } else {
                DiskStatus::Changed
            }
        } else if self.disk.base_hash.is_some() {
            DiskStatus::Deleted
        } else {
            DiskStatus::Unchanged
        };
        self.disk.status
    }

    /// Replace the text with the content on disk as one undo step, keeping cursors and marks
    /// on the lines they were on. Returns whether the text changed.
    pub fn reload(&mut self) -> Result<bool> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| anyhow::anyhow!("No file name"))?;
        let meta = FileMeta::read(&path)?;
        let content = fs::read_to_string(&path)?;
        let changed = self.replace_text(&Rope::from_str(&content));
        self.disk = DiskState::synced(meta, Some(content.as_bytes()));
        self.saved_revision = self.history.current_revision();
        Ok(changed)
    }

    /// Turn the text into `new` with a line-based diff, committed as one revision.
    fn replace_text(&mut self, new: &Rope) -> bool {
        let old = self.text.clone();
        let old_lines: Vec<String> = old.lines().map(|l| l.to_string()).collect();
        let new_lines: Vec<String> = new.lines().map(|l| l.to_string()).collect();
        let deadline = Instant::now() + RELOAD_DIFF_BUDGET;
        let ops = capture_diff_slices_deadline(
            Algorithm::Myers,
            &old_lines,
            &new_lines,
            Some(deadline),
        );

        let edits: Vec<_> = ops
            .iter()
            .filter(|op| op.tag() != DiffTag::Equal)
            .map(|op| {
                let (o, n) = (op.old_range(), op.new_range());
                (
                    old.line_to_char(o.start),
                    old.line_to_char(o.end),
                    Some(new_lines[n].concat()),
                )
            })
            .collect();
        if edits.is_empty() {
            return false;
        }

        // Same line if it survived, otherwise the matching line of its replacement.
        let map_pos = |pos: usize| {
            let line = old.char_to_line(pos.min(old.len_chars()));
            let col = pos.saturating_sub(old.line_to_char(line));
            let new_line = ops
                .iter()
                .find(|op| op.old_range().contains(&line))
                .map_or(line, |op| {
                    let last = op.new_range().len().saturating_sub(1);
                    op.new_range().start + (line - op.old_range().start).min(last)
                })
                .min(new.len_lines() - 1);
            let slice = new.slice(..);
            let new_col = col.min(movement::line_len_no_newline(slice, new_line));
            movement::clamp_normal_pos(slice, new.line_to_char(new_line) + new_col)
        };
        let selection = self
            .selection
            .clone()
            .transform(|r| Range::point(map_pos(r.cursor(old.slice(..)))));
        let marks = self.marks.iter().map(|(&m, &pos)| (m, map_pos(pos))).collect();

        self.commit(Transaction::change(&old, edits).with_selection(selection));
        self.marks = marks;
        true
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

    /// Make everything until `end_undo_block` a single undo step.
    pub fn begin_undo_block(&mut self) {
        self.history.begin_block();
    }

    pub fn end_undo_block(&mut self) {
        self.history.end_block();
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

#[cfg(test)]
mod tests {
    use super::*;

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("velix-doc-{}-{name}", std::process::id()));
            let _ = fs::remove_file(&path);
            Self(path)
        }

        fn with(name: &str, content: &str) -> Self {
            let f = Self::new(name);
            f.write(content);
            f
        }

        fn write(&self, content: &str) {
            fs::write(&self.0, content).unwrap();
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn put_cursor(doc: &mut Document, needle: &str) {
        let text = doc.text.to_string();
        let byte = text.find(needle).unwrap();
        doc.selection = Selection::point(doc.text.byte_to_char(byte));
    }

    fn text_at_cursor(doc: &Document) -> String {
        let pos = doc.selection.primary().head;
        doc.text.slice(pos..).chars().take(3).collect()
    }

    #[test]
    fn reload_keeps_cursor_and_marks_on_their_text_and_is_one_undo_step() {
        let old = "one\ntwo\nthree\nfour\nfive\n";
        let f = TempFile::with("reload.txt", old);
        let mut doc = Document::open(0, &f.0).unwrap();
        put_cursor(&mut doc, "hree");
        doc.marks.insert('a', doc.text.line_to_char(3));

        // Changes both above and below the cursor.
        f.write("zero\none\ntwo\nthree\nfour\nFIVE\nsix\n");
        assert_eq!(doc.check_disk(), DiskStatus::Changed);
        assert!(doc.reload().unwrap());

        assert_eq!(text_at_cursor(&doc), "hre");
        assert_eq!(doc.text.char_to_line(doc.marks[&'a']), 4);
        assert!(!doc.is_modified());
        assert_eq!(doc.disk_status(), DiskStatus::Unchanged);

        assert!(doc.undo());
        assert_eq!(doc.text.to_string(), old);
        assert!(doc.is_modified(), "undoing a reload differs from the disk");
    }

    #[test]
    fn reload_keeps_the_column_when_the_cursor_line_itself_changed() {
        let f = TempFile::with("reload-col.txt", "a\nlet x = 1;\nb\n");
        let mut doc = Document::open(0, &f.0).unwrap();
        put_cursor(&mut doc, "x = 1");
        f.write("a\nlet y = 2;\nb\n");
        doc.reload().unwrap();
        assert_eq!(text_at_cursor(&doc), "y =");
    }

    #[test]
    fn reload_to_a_shorter_file_keeps_the_cursor_inside() {
        let f = TempFile::with("reload-short.txt", "a\nb\nc\nd\n");
        let mut doc = Document::open(0, &f.0).unwrap();
        put_cursor(&mut doc, "d");
        f.write("");
        doc.reload().unwrap();
        assert_eq!(doc.selection.primary().head, 0);
    }

    #[test]
    fn replacing_text_always_gives_exactly_the_new_text_and_undoes() {
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let pieces = ["a\n", "b\n", "\n", "한글\n", "c\r\n", "  a\n", "tail"];
        for _ in 0..3000 {
            let mut text = || -> String {
                (0..next(9)).map(|_| pieces[next(7) as usize]).collect()
            };
            let (old, new) = (text(), text());
            let mut doc = Document::from_str(0, &old, LanguageId::PlainText);
            doc.selection = Selection::point(next(doc.text.len_chars() as u64 + 1) as usize);
            doc.marks.insert('a', next(doc.text.len_chars() as u64 + 1) as usize);
            doc.replace_text(&Rope::from_str(&new));
            assert_eq!(doc.text.to_string(), new, "from {old:?}");
            assert!(doc.selection.primary().head <= doc.text.len_chars());
            assert!(doc.marks[&'a'] <= doc.text.len_chars());
            doc.undo();
            assert_eq!(doc.text.to_string(), old);
        }
    }

    #[test]
    fn rewriting_the_same_content_is_not_a_change() {
        let f = TempFile::with("touch.txt", "same\n");
        let mut doc = Document::open(0, &f.0).unwrap();
        let later = SystemTime::now() + Duration::from_secs(5);
        fs::File::options().write(true).open(&f.0).unwrap().set_modified(later).unwrap();
        assert_eq!(doc.check_disk(), DiskStatus::Unchanged);
    }

    #[test]
    fn a_change_settles_once_two_checks_agree() {
        let f = TempFile::with("settle.txt", "old\n");
        let mut doc = Document::open(0, &f.0).unwrap();
        f.write("");
        assert_eq!(doc.check_disk(), DiskStatus::Changed);
        assert!(!doc.disk_settled());
        f.write("new content\n");
        assert_eq!(doc.check_disk(), DiskStatus::Changed);
        assert!(!doc.disk_settled(), "the file moved again between checks");
        assert_eq!(doc.check_disk(), DiskStatus::Changed);
        assert!(doc.disk_settled());
    }

    #[test]
    fn deleted_and_newly_created_files_are_noticed() {
        let f = TempFile::with("deleted.txt", "x\n");
        let mut doc = Document::open(0, &f.0).unwrap();
        fs::remove_file(&f.0).unwrap();
        assert_eq!(doc.check_disk(), DiskStatus::Deleted);
        doc.save(None).unwrap();
        assert_eq!(doc.check_disk(), DiskStatus::Unchanged);

        let g = TempFile::new("created.txt");
        let mut doc = Document::open(1, &g.0).unwrap();
        assert_eq!(doc.check_disk(), DiskStatus::Unchanged);
        g.write("someone else\n");
        assert_eq!(doc.check_disk(), DiskStatus::Changed);
    }

    #[test]
    fn a_failed_save_to_another_path_keeps_the_original_path() {
        let f = TempFile::with("save-fail.txt", "x\n");
        let mut doc = Document::open(0, &f.0).unwrap();
        assert!(doc.save(Some(std::env::temp_dir())).is_err(), "a directory is not writable");
        assert_eq!(doc.path.as_deref(), Some(f.0.as_path()));
    }
}
