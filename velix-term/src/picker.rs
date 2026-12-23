use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use velix_core::{DiagnosticSeverity, Document, DocumentId};

#[derive(Debug, Clone)]
pub enum PickerTarget {
    File {
        path: PathBuf,
        line: Option<usize>,
    },
    Buffer(DocumentId),
    CurrentLine(usize),
}

#[derive(Debug, Clone)]
pub struct PickerItem {
    pub label: String,
    pub detail: Option<String>,
    pub target: PickerTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Files,
    Buffers,
    Grep,
    Symbols,
    Diagnostics,
}

impl PickerKind {
    pub fn title(&self) -> &'static str {
        match self {
            PickerKind::Files => "File Picker (<Space>f)",
            PickerKind::Buffers => "Buffers (<Space>b)",
            PickerKind::Grep => "Global Grep (<Space>/)",
            PickerKind::Symbols => "Document Symbols (<Space>s)",
            PickerKind::Diagnostics => "Diagnostics (<Space>d)",
        }
    }
}

pub struct PickerState {
    pub kind: PickerKind,
    pub root_dir: PathBuf,
    pub query: String,
    pub all_items: Vec<PickerItem>,
    pub filtered_indices: Vec<usize>,
    pub selected: usize,
    pub preview_cache: Option<(PathBuf, Vec<String>)>,
    matcher: Matcher,
}

impl PickerState {
    pub fn files(root_dir: PathBuf) -> Self {
        let mut items = Vec::new();
        let walker = WalkBuilder::new(&root_dir)
            .hidden(false)
            .git_ignore(true)
            .max_depth(Some(8))
            .build();
        for entry in walker.flatten() {
            if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                let path = entry.into_path();
                if path.components().any(|c| c.as_os_str() == ".git" || c.as_os_str() == "target")
                {
                    continue;
                }
                let rel = path
                    .strip_prefix(&root_dir)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                items.push(PickerItem {
                    label: rel,
                    detail: None,
                    target: PickerTarget::File { path, line: None },
                });
                if items.len() >= 5000 {
                    break;
                }
            }
        }
        items.sort_by(|a, b| a.label.cmp(&b.label));
        Self::new(PickerKind::Files, root_dir, items)
    }

    pub fn buffers(root_dir: PathBuf, docs: &[Document]) -> Self {
        let items = docs
            .iter()
            .map(|d| {
                let modified = if d.is_modified() { " [+]" } else { "" };
                let label = format!("{}{}", d.display_name(), modified);
                let detail = d
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .or_else(|| Some(d.language.name().to_string()));
                PickerItem {
                    label,
                    detail,
                    target: PickerTarget::Buffer(d.id),
                }
            })
            .collect();
        Self::new(PickerKind::Buffers, root_dir, items)
    }

    pub fn grep(root_dir: PathBuf) -> Self {
        Self::new(PickerKind::Grep, root_dir, Vec::new())
    }

    pub fn symbols(root_dir: PathBuf, doc: &Document) -> Self {
        let items = doc
            .syntax
            .as_ref()
            .map(|s| {
                s.document_symbols(&doc.text)
                    .into_iter()
                    .map(|sym| PickerItem {
                        label: format!("[{}] {}", sym.kind, sym.name),
                        detail: Some(format!("Ln {}", sym.line + 1)),
                        target: PickerTarget::CurrentLine(sym.line),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self::new(PickerKind::Symbols, root_dir, items)
    }

    pub fn diagnostics(root_dir: PathBuf, doc: &Document) -> Self {
        let items = doc
            .diagnostics
            .iter()
            .map(|d| {
                let icon = match d.severity {
                    DiagnosticSeverity::Error => "E",
                    DiagnosticSeverity::Warning => "W",
                    DiagnosticSeverity::Info => "I",
                    DiagnosticSeverity::Hint => "H",
                };
                PickerItem {
                    label: format!("[{}] Ln {}: {}", icon, d.start_line + 1, d.message),
                    detail: d.source.clone(),
                    target: PickerTarget::CurrentLine(d.start_line),
                }
            })
            .collect();
        Self::new(PickerKind::Diagnostics, root_dir, items)
    }

    fn new(kind: PickerKind, root_dir: PathBuf, all_items: Vec<PickerItem>) -> Self {
        let filtered_indices: Vec<usize> = (0..all_items.len()).collect();
        let mut state = Self {
            kind,
            root_dir,
            query: String::new(),
            all_items,
            filtered_indices,
            selected: 0,
            preview_cache: None,
            matcher: Matcher::new(Config::DEFAULT),
        };
        state.refresh_preview();
        state
    }

    pub fn update_query(&mut self) {
        if self.kind == PickerKind::Grep {
            self.run_live_grep();
        } else {
            self.run_nucleo_filter();
        }
        self.selected = 0;
        self.refresh_preview();
    }

    fn run_nucleo_filter(&mut self) {
        if self.query.is_empty() {
            self.filtered_indices = (0..self.all_items.len()).collect();
            return;
        }
        let pattern = Pattern::parse(&self.query, CaseMatching::Smart, Normalization::Smart);
        let mut buf = Vec::new();
        let mut scored: Vec<(u32, usize)> = self
            .all_items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                buf.clear();
                let hay = Utf32Str::new(&item.label, &mut buf);
                pattern
                    .score(hay, &mut self.matcher)
                    .map(|score| (score, i))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        self.filtered_indices = scored.into_iter().map(|(_, idx)| idx).collect();
    }

    fn run_live_grep(&mut self) {
        self.all_items.clear();
        self.filtered_indices.clear();
        if self.query.len() < 2 {
            return;
        }
        let needle = self.query.to_lowercase();
        let walker = WalkBuilder::new(&self.root_dir)
            .hidden(false)
            .git_ignore(true)
            .max_depth(Some(8))
            .build();
        for entry in walker.flatten() {
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let path = entry.into_path();
            if path.components().any(|c| c.as_os_str() == ".git" || c.as_os_str() == "target") {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.len() > 512 * 1024 {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(&self.root_dir)
                .unwrap_or(&path)
                .display()
                .to_string();
            for (line_idx, line) in content.lines().enumerate() {
                if line.to_lowercase().contains(&needle) {
                    let snippet = line.trim();
                    let label = format!("{}:{}: {}", rel, line_idx + 1, snippet);
                    self.all_items.push(PickerItem {
                        label,
                        detail: None,
                        target: PickerTarget::File {
                            path: path.clone(),
                            line: Some(line_idx),
                        },
                    });
                    if self.all_items.len() >= 200 {
                        self.filtered_indices = (0..self.all_items.len()).collect();
                        return;
                    }
                }
            }
        }
        self.filtered_indices = (0..self.all_items.len()).collect();
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.filtered_indices.is_empty() {
            self.selected = 0;
            return;
        }
        let len = self.filtered_indices.len() as isize;
        self.selected = ((self.selected as isize + delta).rem_euclid(len)) as usize;
        self.refresh_preview();
    }

    pub fn current_item(&self) -> Option<&PickerItem> {
        let idx = *self.filtered_indices.get(self.selected)?;
        self.all_items.get(idx)
    }

    pub fn refresh_preview(&mut self) {
        let path_opt = match self.current_item().map(|i| &i.target) {
            Some(PickerTarget::File { path, .. }) => Some(path.clone()),
            _ => None,
        };
        let Some(path) = path_opt else {
            self.preview_cache = None;
            return;
        };
        if let Some((cached_path, _)) = &self.preview_cache {
            if cached_path == &path {
                return;
            }
        }
        let lines = read_preview_lines(&path, 120);
        self.preview_cache = Some((path, lines));
    }
}

fn read_preview_lines(path: &Path, max_lines: usize) -> Vec<String> {
    match fs::read_to_string(path) {
        Ok(content) => content
            .lines()
            .take(max_lines)
            .map(ToString::to_string)
            .collect(),
        Err(_) => vec!["<binary or unreadable file>".to_string()],
    }
}
