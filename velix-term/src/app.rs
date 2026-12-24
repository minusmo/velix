use std::path::{Path, PathBuf};

use anyhow::Result;
use crossterm::event::{KeyCode as CtKeyCode, KeyEvent as CtKeyEvent, KeyModifiers};
use tokio::sync::mpsc;
use velix_core::{movement, Assoc, Document, DocumentId, Range, Selection, Transaction};
use velix_lsp::{CompletionCandidate, LspEvent, LspManager};
use velix_vim::{EditorEffect, KeyCode, KeyEvent, Mode, VimEngine, WindowDir};

use crate::picker::{PickerItem, PickerState, PickerTarget};
use crate::theme::Theme;

#[derive(Debug, Clone)]
pub struct EditorOptions {
    pub number: bool,
    pub relativenumber: bool,
    pub inline_diagnostics: bool,
    pub scrolloff: usize,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            number: true,
            relativenumber: true,
            inline_diagnostics: true,
            scrolloff: 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone)]
pub struct Pane {
    pub doc_id: DocumentId,
    pub scroll_row: usize,
    pub scroll_col: usize,
    pub last_height: usize,
}

#[derive(Debug, Clone)]
pub struct CompletionPopup {
    pub items: Vec<CompletionCandidate>,
    pub selected: usize,
}

pub struct App {
    pub root_dir: PathBuf,
    pub documents: Vec<Document>,
    pub next_doc_id: DocumentId,
    pub panes: Vec<Pane>,
    pub active_pane: usize,
    pub split_axis: SplitAxis,
    pub vim: VimEngine,
    pub lsp: LspManager,
    pub theme: Theme,
    pub options: EditorOptions,
    pub picker: Option<PickerState>,
    pub hover_popup: Option<String>,
    pub completion_popup: Option<CompletionPopup>,
    pub help_popup: bool,
    pub status_message: String,
    pub should_quit: bool,
}

impl App {
    pub fn new(
        root_dir: PathBuf,
        files: &[PathBuf],
        lsp_tx: mpsc::UnboundedSender<LspEvent>,
    ) -> Result<Self> {
        let mut app = Self {
            root_dir: root_dir.clone(),
            documents: Vec::new(),
            next_doc_id: 1,
            panes: Vec::new(),
            active_pane: 0,
            split_axis: SplitAxis::Vertical,
            vim: VimEngine::new(),
            lsp: LspManager::new(root_dir, lsp_tx),
            theme: Theme::monochrome(),
            options: EditorOptions::default(),
            picker: None,
            hover_popup: None,
            completion_popup: None,
            help_popup: false,
            status_message: "Velix — Vim modal editing on a Helix engine (<Space>? for help)".into(),
            should_quit: false,
        };

        if files.is_empty() {
            let id = app.alloc_doc_id();
            app.documents.push(Document::empty(id));
            app.panes.push(Pane {
                doc_id: id,
                scroll_row: 0,
                scroll_col: 0,
                last_height: 24,
            });
        } else {
            for (i, path) in files.iter().enumerate() {
                let doc_id = app.open_or_find_doc(path)?;
                if i == 0 {
                    app.panes.push(Pane {
                        doc_id,
                        scroll_row: 0,
                        scroll_col: 0,
                        last_height: 24,
                    });
                }
            }
        }
        Ok(app)
    }

    fn alloc_doc_id(&mut self) -> DocumentId {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        id
    }

    pub fn active_doc_id(&self) -> DocumentId {
        self.panes[self.active_pane].doc_id
    }

    pub fn doc_by_id(&self, id: DocumentId) -> Option<&Document> {
        self.documents.iter().find(|d| d.id == id)
    }

    pub fn doc_by_id_mut(&mut self, id: DocumentId) -> Option<&mut Document> {
        self.documents.iter_mut().find(|d| d.id == id)
    }

    pub fn active_doc(&self) -> &Document {
        let id = self.active_doc_id();
        self.doc_by_id(id).expect("active document must exist")
    }

    pub fn active_doc_mut(&mut self) -> &mut Document {
        let id = self.active_doc_id();
        self.doc_by_id_mut(id).expect("active document must exist")
    }

    pub fn open_or_find_doc(&mut self, path: &Path) -> Result<DocumentId> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root_dir.join(path)
        };
        if let Some(existing) = self
            .documents
            .iter()
            .find(|d| d.path.as_deref() == Some(abs.as_path()))
        {
            return Ok(existing.id);
        }
        let id = self.alloc_doc_id();
        let doc = Document::open(id, &abs)?;
        let lang = doc.language;
        let version = doc.version;
        let text = doc.text.to_string();
        self.documents.push(doc);

        // Auto-start LSP server for this language if installed
        if let Some(client) = self.lsp.ensure_client(lang) {
            client.did_open(&abs, lang.lsp_language_id(), version, &text);
        }
        Ok(id)
    }

    pub fn open_in_active_pane(&mut self, path: &Path, line: Option<usize>, col: Option<usize>) {
        match self.open_or_find_doc(path) {
            Ok(doc_id) => {
                self.panes[self.active_pane].doc_id = doc_id;
                self.panes[self.active_pane].scroll_row = 0;
                self.panes[self.active_pane].scroll_col = 0;
                if let Some(target_line) = line {
                    if let Some(doc) = self.doc_by_id_mut(doc_id) {
                        let total = movement::effective_line_count(doc.text.slice(..));
                        let l = target_line.min(total.saturating_sub(1));
                        let ls = doc.text.line_to_char(l);
                        let llen = movement::line_len_no_newline(doc.text.slice(..), l);
                        let c = col.unwrap_or(0).min(llen.saturating_sub(1));
                        doc.selection = Selection::point(ls + c);
                    }
                }
                self.ensure_cursor_visible(self.active_pane);
                self.status_message = format!("Opened {}", path.display());
            }
            Err(e) => {
                self.status_message = format!("Failed to open {}: {e}", path.display());
            }
        }
    }

    pub fn handle_crossterm_key(&mut self, ct_key: CtKeyEvent) {
        // 1. Help popup consumes any Esc / q / Enter
        if self.help_popup {
            match ct_key.code {
                CtKeyCode::Esc | CtKeyCode::Char('q') | CtKeyCode::Enter => {
                    self.help_popup = false;
                }
                _ => {}
            }
            return;
        }

        // 2. Fuzzy picker modal
        if self.picker.is_some() {
            self.handle_picker_key(ct_key);
            return;
        }

        // 3. LSP Completion menu
        if self.completion_popup.is_some() {
            if self.handle_completion_key(ct_key) {
                return;
            }
        }

        // 4. Dismiss hover popup on Esc or movement
        if self.hover_popup.is_some() {
            self.hover_popup = None;
            if ct_key.code == CtKeyCode::Esc {
                return;
            }
        }

        let Some(key) = translate_key(ct_key) else {
            return;
        };

        let doc_id = self.active_doc_id();
        let prev_version = self.active_doc().version;
        let effects = {
            let doc = self
                .documents
                .iter_mut()
                .find(|d| d.id == doc_id)
                .expect("doc exists");
            self.vim.handle_key(doc, key)
        };

        self.sync_lsp_change(prev_version);

        for eff in effects {
            self.apply_effect(eff);
        }

        self.ensure_cursor_visible(self.active_pane);
    }

    /// Send the active document to its language server if it changed since `prev_version`.
    fn sync_lsp_change(&mut self, prev_version: i32) {
        let (new_version, lang, path_opt, full_text) = {
            let doc = self.active_doc();
            (
                doc.version,
                doc.language,
                doc.path.clone(),
                if doc.version != prev_version {
                    Some(doc.text.to_string())
                } else {
                    None
                },
            )
        };
        if let (Some(path), Some(text)) = (path_opt, full_text) {
            if let Some(client) = self.lsp.get(lang) {
                client.did_change(&path, new_version, &text);
            }
        }
    }

    fn handle_picker_key(&mut self, key: CtKeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            CtKeyCode::Esc => {
                self.picker = None;
            }
            CtKeyCode::Down | CtKeyCode::Tab => {
                if let Some(p) = self.picker.as_mut() {
                    p.move_selection(1);
                }
            }
            CtKeyCode::Up | CtKeyCode::BackTab => {
                if let Some(p) = self.picker.as_mut() {
                    p.move_selection(-1);
                }
            }
            CtKeyCode::Char('n') | CtKeyCode::Char('j') if ctrl => {
                if let Some(p) = self.picker.as_mut() {
                    p.move_selection(1);
                }
            }
            CtKeyCode::Char('p') | CtKeyCode::Char('k') if ctrl => {
                if let Some(p) = self.picker.as_mut() {
                    p.move_selection(-1);
                }
            }
            CtKeyCode::Enter => {
                let chosen = self
                    .picker
                    .as_ref()
                    .and_then(|p| p.current_item().cloned());
                self.picker = None;
                if let Some(item) = chosen {
                    self.activate_picker_item(item);
                }
            }
            CtKeyCode::Backspace => {
                if let Some(p) = self.picker.as_mut() {
                    p.query.pop();
                    p.update_query();
                }
            }
            CtKeyCode::Char(c) if !ctrl => {
                if let Some(p) = self.picker.as_mut() {
                    p.query.push(c);
                    p.update_query();
                }
            }
            _ => {}
        }
    }

    fn activate_picker_item(&mut self, item: PickerItem) {
        match item.target {
            PickerTarget::File { path, line } => {
                self.open_in_active_pane(&path, line, None);
            }
            PickerTarget::Buffer(doc_id) => {
                if self.doc_by_id(doc_id).is_some() {
                    self.panes[self.active_pane].doc_id = doc_id;
                    self.ensure_cursor_visible(self.active_pane);
                }
            }
            PickerTarget::CurrentLine(line) => {
                let doc = self.active_doc_mut();
                let pos = movement::move_to_line(doc.text.slice(..), line + 1);
                doc.selection = Selection::point(pos);
                self.ensure_cursor_visible(self.active_pane);
            }
        }
    }

    fn handle_completion_key(&mut self, key: CtKeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            CtKeyCode::Esc => {
                self.completion_popup = None;
                true
            }
            CtKeyCode::Down | CtKeyCode::Tab => {
                if let Some(pop) = self.completion_popup.as_mut() {
                    if !pop.items.is_empty() {
                        pop.selected = (pop.selected + 1) % pop.items.len();
                    }
                }
                true
            }
            CtKeyCode::Up | CtKeyCode::BackTab => {
                if let Some(pop) = self.completion_popup.as_mut() {
                    if !pop.items.is_empty() {
                        pop.selected = (pop.selected + pop.items.len() - 1) % pop.items.len();
                    }
                }
                true
            }
            CtKeyCode::Char('n') if ctrl => {
                if let Some(pop) = self.completion_popup.as_mut() {
                    if !pop.items.is_empty() {
                        pop.selected = (pop.selected + 1) % pop.items.len();
                    }
                }
                true
            }
            CtKeyCode::Char('p') if ctrl => {
                if let Some(pop) = self.completion_popup.as_mut() {
                    if !pop.items.is_empty() {
                        pop.selected = (pop.selected + pop.items.len() - 1) % pop.items.len();
                    }
                }
                true
            }
            CtKeyCode::Enter => {
                let chosen = self
                    .completion_popup
                    .take()
                    .and_then(|pop| pop.items.into_iter().nth(pop.selected));
                if let Some(cand) = chosen {
                    let prev_version = self.active_doc().version;
                    let doc = self.active_doc_mut();
                    // Replace the identifier typed so far, not just insert after it.
                    let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                        let end = r.head.min(doc.text.len_chars());
                        let prefix = doc
                            .text
                            .chars_at(end)
                            .reversed()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .count();
                        (end - prefix, end, Some(cand.insert_text.clone()))
                    });
                    let cursors = doc.selection.clone().transform(|r| {
                        Range::point(tx.changes.map_pos(r.head, Assoc::After))
                    });
                    doc.commit(tx.with_selection(cursors));
                    self.sync_lsp_change(prev_version);
                }
                true
            }
            _ => {
                self.completion_popup = None;
                false
            }
        }
    }

    fn apply_effect(&mut self, effect: EditorEffect) {
        match effect {
            EditorEffect::StatusMessage(msg) => self.status_message = msg,
            EditorEffect::OpenFilePicker => {
                self.picker = Some(PickerState::files(self.root_dir.clone()));
            }
            EditorEffect::OpenBufferPicker => {
                self.picker = Some(PickerState::buffers(
                    self.root_dir.clone(),
                    &self.documents,
                ));
            }
            EditorEffect::OpenGrepPicker => {
                self.picker = Some(PickerState::grep(self.root_dir.clone()));
            }
            EditorEffect::OpenSymbolPicker => {
                let doc = self.active_doc();
                self.picker = Some(PickerState::symbols(self.root_dir.clone(), doc));
            }
            EditorEffect::OpenDiagnosticsPicker => {
                let doc = self.active_doc();
                self.picker = Some(PickerState::diagnostics(self.root_dir.clone(), doc));
            }
            EditorEffect::OpenHelp => {
                self.help_popup = true;
            }
            EditorEffect::LspHover => self.trigger_lsp_action(|client, path, line, col| {
                client.request_hover(path, line, col);
            }),
            EditorEffect::LspGotoDefinition => {
                self.trigger_lsp_action(|client, path, line, col| {
                    client.request_definition(path, line, col);
                })
            }
            EditorEffect::LspReferences => self.trigger_lsp_action(|client, path, line, col| {
                client.request_references(path, line, col);
            }),
            EditorEffect::LspCompletion => self.trigger_lsp_action(|client, path, line, col| {
                client.request_completion(path, line, col);
            }),
            EditorEffect::LspRename => {
                self.status_message = "Tip: use <C-n> multi-cursor or :%s/old/new/g to rename!".into();
            }
            EditorEffect::LspCodeAction => {
                self.status_message = "LSP code actions are not supported yet".into();
            }
            EditorEffect::LspInfo => {
                let lang = self.active_doc().language;
                self.status_message = self.lsp.detailed_info(lang);
            }
            EditorEffect::NextDiagnostic => self.jump_diagnostic(true),
            EditorEffect::PrevDiagnostic => self.jump_diagnostic(false),
            EditorEffect::Save { path, quit, force } => {
                let path_override = path.map(|p| {
                    let pb = PathBuf::from(p);
                    if pb.is_absolute() {
                        pb
                    } else {
                        self.root_dir.join(pb)
                    }
                });
                if let Some(target) = path_override.as_deref() {
                    let is_own_path = self.active_doc().path.as_deref() == Some(target);
                    if !force && !is_own_path && target.exists() {
                        self.status_message =
                            format!("{} exists (use :w! to overwrite)", target.display());
                        return;
                    }
                }
                let save_res = self.active_doc_mut().save(path_override);
                match save_res {
                    Ok(saved_path) => {
                        let lang = self.active_doc().language;
                        let text = self.active_doc().text.to_string();
                        if let Some(client) = self.lsp.get(lang) {
                            client.did_save(&saved_path, &text);
                        }
                        self.status_message = format!("Written {}", saved_path.display());
                        if quit {
                            match self.documents.iter().find(|d| d.is_modified()) {
                                Some(unsaved) => {
                                    self.status_message = format!(
                                        "Written, but {} has unsaved changes (:bn then :w, or :q! to discard)",
                                        unsaved.display_name()
                                    );
                                }
                                None => self.should_quit = true,
                            }
                        }
                    }
                    Err(e) => {
                        self.status_message = format!("Save error: {e}");
                    }
                }
            }
            EditorEffect::Quit { force } => {
                if !force && self.documents.iter().any(|d| d.is_modified()) {
                    self.status_message =
                        "Unsaved changes exist! Use :w to save or :q! to force quit.".into();
                } else {
                    self.should_quit = true;
                }
            }
            EditorEffect::EditFile(p) => {
                self.open_in_active_pane(Path::new(&p), None, None);
            }
            EditorEffect::BufferNext => self.cycle_buffer(1),
            EditorEffect::BufferPrev => self.cycle_buffer(-1),
            EditorEffect::BufferDelete { force } => {
                if self.documents.len() <= 1 {
                    self.status_message = "Cannot close the last buffer (use :q)".into();
                    return;
                }
                let id = self.active_doc_id();
                if !force && self.active_doc().is_modified() {
                    self.status_message = "Buffer has unsaved changes (use :bd! to force)".into();
                    return;
                }
                self.documents.retain(|d| d.id != id);
                let fallback = self.documents[0].id;
                for pane in &mut self.panes {
                    if pane.doc_id == id {
                        pane.doc_id = fallback;
                    }
                }
            }
            EditorEffect::SplitVertical => {
                self.split_axis = SplitAxis::Vertical;
                let clone = self.panes[self.active_pane].clone();
                self.panes.push(clone);
                self.active_pane = self.panes.len() - 1;
            }
            EditorEffect::SplitHorizontal => {
                self.split_axis = SplitAxis::Horizontal;
                let clone = self.panes[self.active_pane].clone();
                self.panes.push(clone);
                self.active_pane = self.panes.len() - 1;
            }
            EditorEffect::WindowFocus(dir) => {
                if self.panes.len() > 1 {
                    match dir {
                        WindowDir::Left | WindowDir::Up => {
                            self.active_pane = self.active_pane.saturating_sub(1);
                        }
                        WindowDir::Right | WindowDir::Down => {
                            self.active_pane = (self.active_pane + 1).min(self.panes.len() - 1);
                        }
                    }
                }
            }
            EditorEffect::WindowNext => {
                if !self.panes.is_empty() {
                    self.active_pane = (self.active_pane + 1) % self.panes.len();
                }
            }
            EditorEffect::WindowClose => {
                if self.panes.len() > 1 {
                    self.panes.remove(self.active_pane);
                    if self.active_pane >= self.panes.len() {
                        self.active_pane = self.panes.len() - 1;
                    }
                } else {
                    self.apply_effect(EditorEffect::Quit { force: false });
                }
            }
            EditorEffect::ScrollHalfPageDown => self.scroll_by_fraction(1, 2),
            EditorEffect::ScrollHalfPageUp => self.scroll_by_fraction(-1, 2),
            EditorEffect::ScrollPageDown => self.scroll_by_fraction(1, 1),
            EditorEffect::ScrollPageUp => self.scroll_by_fraction(-1, 1),
            EditorEffect::ScrollLineDown(count) => self.scroll_lines(count as isize),
            EditorEffect::ScrollLineUp(count) => self.scroll_lines(-(count as isize)),
            EditorEffect::CenterView => self.align_view(0.5),
            EditorEffect::TopView => self.align_view(0.0),
            EditorEffect::BottomView => self.align_view(1.0),
            EditorEffect::SetOption { name, value } => match name.as_str() {
                "number" | "nu" => self.options.number = true,
                "nonumber" | "nonu" => self.options.number = false,
                "relativenumber" | "rnu" => self.options.relativenumber = true,
                "norelativenumber" | "nornu" => self.options.relativenumber = false,
                "diagnostics" => self.options.inline_diagnostics = true,
                "nodiagnostics" => self.options.inline_diagnostics = false,
                "tabstop" | "ts" => {
                    self.status_message = format!("tabstop={}", self.vim.tabstop);
                }
                _ => {
                    self.status_message = format!(
                        "Option '{name}'{} not recognized",
                        value.map(|v| format!("={v}")).unwrap_or_default()
                    );
                }
            },
            EditorEffect::SetTheme(name) => {
                if let Some(t) = Theme::by_name(&name) {
                    self.status_message = format!("Theme switched to {}", t.name);
                    self.theme = t;
                } else {
                    self.status_message =
                        format!("Unknown theme '{name}'. Try: monochrome, catppuccin, tokyonight, gruvbox, helix");
                }
            }
        }
    }

    fn trigger_lsp_action<F>(&mut self, f: F)
    where
        F: FnOnce(&velix_lsp::LspClient, &Path, usize, usize),
    {
        let doc = self.active_doc();
        let Some(path) = doc.path.clone() else {
            self.status_message = "LSP requires a saved file on disk".into();
            return;
        };
        let lang = doc.language;
        let pos = doc.selection.primary().cursor(doc.text.slice(..));
        let line = doc
            .text
            .char_to_line(pos.min(doc.text.len_chars().saturating_sub(1)));
        let col = pos.saturating_sub(doc.text.line_to_char(line));

        if let Some(client) = self.lsp.get(lang) {
            f(client, &path, line, col);
        } else {
            self.status_message = self.lsp.detailed_info(lang);
        }
    }

    fn jump_diagnostic(&mut self, forward: bool) {
        let doc = self.active_doc_mut();
        if doc.diagnostics.is_empty() {
            self.status_message = "No diagnostics in current buffer".into();
            return;
        }
        let pos = doc.selection.primary().cursor(doc.text.slice(..));
        let cur_line = doc
            .text
            .char_to_line(pos.min(doc.text.len_chars().saturating_sub(1)));
        let target = if forward {
            doc.diagnostics
                .iter()
                .find(|d| d.start_line > cur_line)
                .or_else(|| doc.diagnostics.first())
                .cloned()
        } else {
            doc.diagnostics
                .iter()
                .rev()
                .find(|d| d.start_line < cur_line)
                .or_else(|| doc.diagnostics.last())
                .cloned()
        };
        if let Some(d) = target {
            let ls = doc
                .text
                .line_to_char(d.start_line.min(doc.text.len_lines().saturating_sub(1)));
            doc.selection = Selection::point(ls + d.start_col);
            self.status_message = format!("Ln {}: {}", d.start_line + 1, d.message);
        }
    }

    fn cycle_buffer(&mut self, delta: isize) {
        if self.documents.len() <= 1 {
            return;
        }
        let cur_id = self.active_doc_id();
        if let Some(idx) = self.documents.iter().position(|d| d.id == cur_id) {
            let next = ((idx as isize + delta).rem_euclid(self.documents.len() as isize)) as usize;
            self.panes[self.active_pane].doc_id = self.documents[next].id;
            self.panes[self.active_pane].scroll_row = 0;
            self.ensure_cursor_visible(self.active_pane);
        }
    }

    fn scroll_by_fraction(&mut self, sign: isize, denom: usize) {
        let height = self.panes[self.active_pane].last_height.max(4);
        let step = (height / denom).max(1);
        let dir = if sign > 0 {
            velix_core::Direction::Forward
        } else {
            velix_core::Direction::Backward
        };
        let doc = self.active_doc_mut();
        let slice = doc.text.slice(..);
        doc.selection = doc.selection.clone().transform(|r| {
            let (p, _) = movement::move_vertically(slice, r.cursor(slice), dir, step, None, false);
            velix_core::Range::point(p)
        });
        let pane = &mut self.panes[self.active_pane];
        if sign > 0 {
            pane.scroll_row = pane.scroll_row.saturating_add(step);
        } else {
            pane.scroll_row = pane.scroll_row.saturating_sub(step);
        }
    }

    fn scroll_lines(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        let doc_id = self.panes[self.active_pane].doc_id;
        let Some(total_lines) = self
            .doc_by_id(doc_id)
            .map(|d| movement::effective_line_count(d.text.slice(..)))
        else {
            return;
        };
        if total_lines == 0 {
            return;
        }

        let pane = &mut self.panes[self.active_pane];
        let h = pane.last_height.max(1);
        let off = self.options.scrolloff.min(h.saturating_sub(1) / 2);
        let max_scroll = total_lines.saturating_sub(1 + off);

        if delta > 0 {
            pane.scroll_row = pane.scroll_row.saturating_add(delta as usize).min(max_scroll);
        } else {
            pane.scroll_row = pane.scroll_row.saturating_sub(delta.unsigned_abs());
        }

        let scroll_row = pane.scroll_row;
        let min_line = (scroll_row + off).min(total_lines - 1);
        let max_line = (scroll_row + h)
            .saturating_sub(off + 1)
            .min(total_lines - 1);

        let mode = self.vim.mode;
        let Some(doc) = self.doc_by_id_mut(doc_id) else {
            return;
        };
        let slice = doc.text.slice(..);
        let len = slice.len_chars();
        if len == 0 {
            return;
        }

        let primary_pos = doc.selection.primary().cursor(slice);
        let cur_line = slice
            .char_to_line(primary_pos.min(len.saturating_sub(1)))
            .min(total_lines - 1);

        let target_line = if delta > 0 && cur_line < min_line {
            Some(min_line)
        } else if delta < 0 && cur_line > max_line {
            Some(max_line)
        } else {
            None
        };

        if let Some(target_line) = target_line {
            let line_diff = target_line.abs_diff(cur_line);
            let dir = if target_line > cur_line {
                velix_core::Direction::Forward
            } else {
                velix_core::Direction::Backward
            };
            let new_sel = doc.selection.clone().transform(|r| {
                let pos = r.cursor(slice);
                let (new_pos, _) =
                    movement::move_vertically(slice, pos, dir, line_diff, None, false);
                match mode {
                    Mode::Visual => {
                        let anchor_char = if r.head >= r.anchor {
                            r.anchor
                        } else {
                            r.anchor.saturating_sub(1)
                        };
                        if new_pos >= anchor_char {
                            velix_core::Range::new(anchor_char, (new_pos + 1).min(len))
                        } else {
                            velix_core::Range::new((anchor_char + 1).min(len), new_pos)
                        }
                    }
                    Mode::VisualLine => {
                        let anchor_char = if r.head >= r.anchor {
                            r.anchor
                        } else {
                            r.anchor.saturating_sub(1)
                        };
                        let a_line = slice.char_to_line(anchor_char.min(len.saturating_sub(1)));
                        let t_line = slice.char_to_line(new_pos.min(len.saturating_sub(1)));
                        let lo = a_line.min(t_line);
                        let hi = a_line.max(t_line);
                        let s = slice.line_to_char(lo);
                        let e = if hi + 1 < slice.len_lines() {
                            slice.line_to_char(hi + 1)
                        } else {
                            len
                        };
                        if t_line >= a_line {
                            velix_core::Range::new(s, e)
                        } else {
                            velix_core::Range::new(e, s)
                        }
                    }
                    _ => velix_core::Range::point(new_pos),
                }
            });
            doc.selection = new_sel;
        }
    }

    fn align_view(&mut self, ratio: f32) {
        let doc = self.active_doc();
        let pos = doc.selection.primary().cursor(doc.text.slice(..));
        let cur_line = doc
            .text
            .char_to_line(pos.min(doc.text.len_chars().saturating_sub(1)));
        let pane = &mut self.panes[self.active_pane];
        let offset = ((pane.last_height as f32) * ratio) as usize;
        pane.scroll_row = cur_line.saturating_sub(offset);
    }

    pub fn ensure_cursor_visible(&mut self, pane_idx: usize) {
        let doc_id = self.panes[pane_idx].doc_id;
        let Some(doc) = self.doc_by_id(doc_id) else {
            return;
        };
        let pos = doc.selection.primary().cursor(doc.text.slice(..));
        let line = if doc.text.len_chars() == 0 {
            0
        } else {
            doc.text.char_to_line(pos.min(doc.text.len_chars() - 1))
        };
        let pane = &mut self.panes[pane_idx];
        let h = pane.last_height.max(1);
        let off = self.options.scrolloff.min(h.saturating_sub(1) / 2);
        if line < pane.scroll_row + off {
            pane.scroll_row = line.saturating_sub(off);
        } else if line + off >= pane.scroll_row + h {
            pane.scroll_row = (line + off + 1).saturating_sub(h);
        }
    }

    pub fn handle_lsp_event(&mut self, ev: LspEvent) {
        match ev {
            LspEvent::Initialized {
                language,
                server_name,
            } => {
                self.lsp.mark_initialized(language);
                self.status_message = format!("LSP ready: {server_name} ({})", language.name());
            }
            LspEvent::Diagnostics { path, diagnostics } => {
                for doc in &mut self.documents {
                    if doc.path.as_deref() == Some(path.as_path()) {
                        doc.diagnostics = diagnostics.clone();
                    }
                }
            }
            LspEvent::HoverResult { text } => {
                self.hover_popup = Some(text);
            }
            LspEvent::DefinitionResult { path, line, col } => {
                self.open_in_active_pane(&path, Some(line), Some(col));
            }
            LspEvent::ReferencesResult { locations } => {
                if locations.is_empty() {
                    self.status_message = "LSP: no references found".into();
                } else {
                    let items: Vec<PickerItem> = locations
                        .into_iter()
                        .map(|(path, line, col)| {
                            let rel = path
                                .strip_prefix(&self.root_dir)
                                .unwrap_or(&path)
                                .display()
                                .to_string();
                            PickerItem {
                                label: format!("{rel}:{}:{}", line + 1, col + 1),
                                detail: None,
                                target: PickerTarget::File {
                                    path,
                                    line: Some(line),
                                },
                            }
                        })
                        .collect();
                    let mut p = PickerState::grep(self.root_dir.clone());
                    p.all_items = items;
                    p.filtered_indices = (0..p.all_items.len()).collect();
                    p.refresh_preview();
                    self.picker = Some(p);
                }
            }
            LspEvent::CompletionResult { items } => {
                if items.is_empty() {
                    self.status_message = "LSP: no completions".into();
                } else {
                    self.completion_popup = Some(CompletionPopup { items, selected: 0 });
                }
            }
            LspEvent::Exited {
                language,
                server_name,
            } => {
                self.lsp.mark_exited(language, &server_name);
                self.status_message = format!("LSP: {server_name} exited ({})", language.name());
            }
            LspEvent::Status(s) => {
                self.status_message = s;
            }
        }
    }

    pub fn mode(&self) -> Mode {
        self.vim.mode
    }
}

fn translate_key(ct: CtKeyEvent) -> Option<KeyEvent> {
    let ctrl = ct.modifiers.contains(KeyModifiers::CONTROL);
    let alt = ct.modifiers.contains(KeyModifiers::ALT);
    let code = match ct.code {
        CtKeyCode::Char(c) => KeyCode::Char(c),
        CtKeyCode::Enter => KeyCode::Enter,
        CtKeyCode::Esc => KeyCode::Esc,
        CtKeyCode::Backspace => KeyCode::Backspace,
        CtKeyCode::Delete => KeyCode::Delete,
        CtKeyCode::Tab => KeyCode::Tab,
        CtKeyCode::BackTab => KeyCode::BackTab,
        CtKeyCode::Left => KeyCode::Left,
        CtKeyCode::Right => KeyCode::Right,
        CtKeyCode::Up => KeyCode::Up,
        CtKeyCode::Down => KeyCode::Down,
        CtKeyCode::Home => KeyCode::Home,
        CtKeyCode::End => KeyCode::End,
        CtKeyCode::PageUp => KeyCode::PageUp,
        CtKeyCode::PageDown => KeyCode::PageDown,
        _ => return None,
    };
    Some(KeyEvent { code, ctrl, alt })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture {
        dir: PathBuf,
        app: App,
    }

    impl Fixture {
        /// Open `files` (name, content) from a fresh temp directory.
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let dir = std::env::temp_dir().join(format!("velix-app-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let paths: Vec<PathBuf> = files
                .iter()
                .map(|(file, content)| {
                    let path = dir.join(file);
                    fs::write(&path, content).unwrap();
                    path
                })
                .collect();
            let (tx, _rx) = mpsc::unbounded_channel();
            let app = App::new(dir.clone(), &paths, tx).unwrap();
            Self { dir, app }
        }

        fn keys(&mut self, seq: &str) {
            for c in seq.chars() {
                let code = match c {
                    '\n' => CtKeyCode::Enter,
                    c => CtKeyCode::Char(c),
                };
                self.app
                    .handle_crossterm_key(CtKeyEvent::new(code, KeyModifiers::NONE));
            }
        }

        fn read(&self, file: &str) -> String {
            fs::read_to_string(self.dir.join(file)).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn write_quit_refuses_to_drop_unsaved_changes_in_other_buffers() {
        let mut f = Fixture::new("wq-other", &[("a.txt", "aaa\n"), ("b.txt", "bbb\n")]);
        f.keys("x:bn\nx:wq\n");
        assert_eq!(f.read("b.txt"), "bb\n");
        assert!(!f.app.should_quit, "a.txt still has unsaved changes");
        assert!(f.app.status_message.contains("a.txt"), "{}", f.app.status_message);
    }

    #[test]
    fn write_quit_exits_when_every_buffer_is_saved() {
        let mut f = Fixture::new("wq-clean", &[("a.txt", "aaa\n"), ("b.txt", "bbb\n")]);
        f.keys("x:wq\n");
        assert_eq!(f.read("a.txt"), "aa\n");
        assert!(f.app.should_quit);
    }

    #[test]
    fn write_to_another_existing_file_needs_force() {
        let mut f = Fixture::new("w-clobber", &[("a.txt", "aaa\n")]);
        fs::write(f.dir.join("other.txt"), "precious\n").unwrap();

        f.keys(":w other.txt\n");
        assert_eq!(f.read("other.txt"), "precious\n");
        assert!(f.app.status_message.contains("exists"), "{}", f.app.status_message);

        f.keys(":w! other.txt\n");
        assert_eq!(f.read("other.txt"), "aaa\n");
    }

    #[test]
    fn write_to_the_buffers_own_path_does_not_need_force() {
        let mut f = Fixture::new("w-self", &[("a.txt", "aaa\n")]);
        f.keys("x:w a.txt\n");
        assert_eq!(f.read("a.txt"), "aa\n");
    }

    #[test]
    fn accepting_a_completion_replaces_the_typed_prefix() {
        let mut f = Fixture::new("completion", &[("a.txt", "fmt.Prin\n")]);
        f.keys("A");
        f.app.completion_popup = Some(CompletionPopup {
            items: vec![CompletionCandidate {
                label: "Println".into(),
                detail: None,
                insert_text: "Println".into(),
            }],
            selected: 0,
        });
        f.keys("\n");
        assert_eq!(f.app.active_doc().text.to_string(), "fmt.Println\n");
    }

    #[test]
    fn ctrl_e_and_ctrl_y_scroll_viewport_and_clamp_cursor() {
        let content: String = (1..=60).map(|i| format!("line {i}\n")).collect();
        let mut f = Fixture::new("scroll-ey", &[("lines.txt", &content)]);
        f.app.panes[0].last_height = 20;
        f.app.options.scrolloff = 3;

        let cur_line = |app: &App| -> usize {
            let doc = app.active_doc();
            let pos = doc.selection.primary().cursor(doc.text.slice(..));
            doc.text.char_to_line(pos)
        };

        // Put cursor in the middle of viewport (line 10, scroll_row 0)
        f.keys("10j");
        assert_eq!(cur_line(&f.app), 10);
        assert_eq!(f.app.panes[0].scroll_row, 0);

        // <C-e> scrolls viewport down by 1 without moving cursor
        f.app.handle_crossterm_key(CtKeyEvent::new(
            CtKeyCode::Char('e'),
            KeyModifiers::CONTROL,
        ));
        assert_eq!(f.app.panes[0].scroll_row, 1);
        assert_eq!(cur_line(&f.app), 10);

        // 10<C-e> scrolls down 10 more lines (scroll_row = 11); min visible line is 11 + 3 = 14,
        // so cursor is pushed down to line 14
        f.keys("10");
        f.app.handle_crossterm_key(CtKeyEvent::new(
            CtKeyCode::Char('e'),
            KeyModifiers::CONTROL,
        ));
        assert_eq!(f.app.panes[0].scroll_row, 11);
        assert_eq!(cur_line(&f.app), 14);

        // <C-y> scrolls viewport up by 1 without moving cursor (14 <= 10 + 20 - 4 = 26)
        f.app.handle_crossterm_key(CtKeyEvent::new(
            CtKeyCode::Char('y'),
            KeyModifiers::CONTROL,
        ));
        assert_eq!(f.app.panes[0].scroll_row, 10);
        assert_eq!(cur_line(&f.app), 14);

        // Move cursor near bottom (line 26, scroll_row still 10), then 3<C-y> scrolls to 7
        // and pulls cursor up to 7 + 20 - 4 = 23
        f.keys("12j");
        assert_eq!(cur_line(&f.app), 26);
        assert_eq!(f.app.panes[0].scroll_row, 10);

        f.keys("3");
        f.app.handle_crossterm_key(CtKeyEvent::new(
            CtKeyCode::Char('y'),
            KeyModifiers::CONTROL,
        ));
        assert_eq!(f.app.panes[0].scroll_row, 7);
        assert_eq!(cur_line(&f.app), 23);
    }

    #[test]
    fn ctrl_e_in_visual_mode_extends_selection_instead_of_dropping_it() {
        let content: String = (1..=40).map(|i| format!("line {i}\n")).collect();
        let mut f = Fixture::new("scroll-visual", &[("lines.txt", &content)]);
        f.app.panes[0].last_height = 15;
        f.app.options.scrolloff = 2;

        // Start Visual mode on line 0, then 5<C-e>
        f.keys("v5");
        f.app.handle_crossterm_key(CtKeyEvent::new(
            CtKeyCode::Char('e'),
            KeyModifiers::CONTROL,
        ));
        assert_eq!(f.app.mode(), Mode::Visual);
        assert_eq!(f.app.panes[0].scroll_row, 5);
        let r = f.app.active_doc().selection.primary();
        assert_eq!(r.anchor, 0);
        assert!(r.to() > r.from());
    }
}
