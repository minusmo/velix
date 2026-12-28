use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{KeyCode as CtKeyCode, KeyEvent as CtKeyEvent, KeyModifiers};
use tokio::sync::mpsc;
use velix_core::{
    movement, Assoc, DiskStatus, Document, DocumentId, LanguageId, Range, Selection, Syntax,
    Transaction,
};
use velix_lsp::{CompletionCandidate, LspEvent, LspManager};
use velix_vim::{EditorEffect, KeyCode, KeyEvent, Mode, RegisterContent, VimEngine, WindowDir};

use crate::config::{Config, ExplorerConfig, ExplorerPosition, LspServerConfig, UpdateConfig};
use crate::explorer::{ExplorerPrompt, ExplorerState};
use crate::picker::{PickerItem, PickerState, PickerTarget};
use crate::theme::Theme;
use crate::updater::{
    self, CheckOutcome, ReleaseInfo, UpdateEvent,
};

/// How long a macro may run before the screen is redrawn and typed keys are looked at.
const MACRO_SLICE: Duration = Duration::from_millis(30);

/// Keys of a macro still to be played. Nested macros stack up on top of it.
struct MacroFrame {
    keys: Vec<KeyEvent>,
    next: usize,
    passes_left: usize,
}

#[derive(Debug, Clone)]
pub struct EditorOptions {
    pub number: bool,
    pub relativenumber: bool,
    pub inline_diagnostics: bool,
    pub scrolloff: usize,
    pub explorer_position: ExplorerPosition,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            number: true,
            relativenumber: true,
            inline_diagnostics: true,
            scrolloff: 5,
            explorer_position: ExplorerPosition::Left,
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
    pub update_config: UpdateConfig,
    pub available_update: Option<ReleaseInfo>,
    pub update_in_progress: bool,
    pub explorer: Option<ExplorerState>,
    pub explorer_open: bool,
    pub explorer_focused: bool,
    pub picker: Option<PickerState>,
    pub hover_popup: Option<String>,
    pub completion_popup: Option<CompletionPopup>,
    pub help_popup: bool,
    pub status_message: String,
    pub should_quit: bool,
    /// Optional path to `~/.config/velix/config.toml` for persisting `:set` / `:theme`.
    config_path: Option<PathBuf>,
    /// Preserved `[lsp.<lang>]` entries from `config.toml` so `:set` / `:theme` saves keep them.
    lsp_configs: BTreeMap<String, LspServerConfig>,
    /// Channel for background update check/install tasks (attached in `main.rs`).
    update_tx: Option<mpsc::UnboundedSender<UpdateEvent>>,
    /// Buffers whose current disk content could not be loaded, so it is not retried.
    unreadable: HashSet<DocumentId>,
    macro_frames: Vec<MacroFrame>,
    /// A macro was started and its undo step is still open.
    macro_active: bool,
    /// Document versions the language servers know about while a macro runs.
    macro_synced: Vec<(DocumentId, i32)>,
    /// Keys typed while a macro runs.
    typeahead: VecDeque<CtKeyEvent>,
}

impl App {
    #[cfg(test)]
    pub fn new(
        root_dir: PathBuf,
        files: &[PathBuf],
        lsp_tx: mpsc::UnboundedSender<LspEvent>,
    ) -> Result<Self> {
        Self::new_with_config(root_dir, files, lsp_tx, None)
    }

    /// Create an `App`, loading `config_path` (including `[lsp.<lang>]` overrides)
    /// *before* opening `files` so initial buffers start the user-configured LSPs.
    pub fn new_with_config(
        root_dir: PathBuf,
        files: &[PathBuf],
        lsp_tx: mpsc::UnboundedSender<LspEvent>,
        config_path: Option<PathBuf>,
    ) -> Result<Self> {
        let mut regular_files = Vec::new();
        let mut initial_dir: Option<PathBuf> = None;
        for path in files {
            let abs = normalize_path(path, &root_dir);
            if abs.is_dir() {
                if initial_dir.is_none() {
                    initial_dir = Some(abs);
                }
            } else {
                regular_files.push(path.clone());
            }
        }
        let effective_root = initial_dir.clone().unwrap_or(root_dir);

        let mut app = Self {
            root_dir: effective_root.clone(),
            documents: Vec::new(),
            next_doc_id: 1,
            panes: Vec::new(),
            active_pane: 0,
            split_axis: SplitAxis::Vertical,
            vim: VimEngine::new(),
            lsp: LspManager::new(effective_root, lsp_tx),
            theme: Theme::monochrome(),
            options: EditorOptions::default(),
            update_config: UpdateConfig::default(),
            available_update: None,
            update_in_progress: false,
            explorer: None,
            explorer_open: false,
            explorer_focused: false,
            picker: None,
            hover_popup: None,
            completion_popup: None,
            help_popup: false,
            status_message: "Velix — Vim modal editing on a Helix engine (<Space>? for help)".into(),
            should_quit: false,
            config_path: None,
            lsp_configs: BTreeMap::new(),
            update_tx: None,
            unreadable: HashSet::new(),
            macro_frames: Vec::new(),
            macro_active: false,
            macro_synced: Vec::new(),
            typeahead: VecDeque::new(),
        };

        if let Some(path) = config_path {
            app.load_config(path);
        }

        if regular_files.is_empty() {
            let id = app.alloc_doc_id();
            app.documents.push(Document::empty(id));
            app.panes.push(Pane {
                doc_id: id,
                scroll_row: 0,
                scroll_col: 0,
                last_height: 24,
            });
        } else {
            for (i, path) in regular_files.iter().enumerate() {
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

        if let Some(dir) = initial_dir {
            app.open_explorer(Some(&dir));
        }

        Ok(app)
    }

    /// Attach a config file path, creating a default config file if missing,
    /// then loading and applying any persisted settings from it.
    pub fn load_config(&mut self, path: PathBuf) {
        let init_err = Config::ensure_default_file(&path).err();
        match Config::load(&path) {
            Ok(cfg) => {
                if let Some(theme) = Theme::by_name(&cfg.theme) {
                    self.theme = theme;
                }
                self.vim.registers.unnamed_clipboard = cfg.unnamed_clipboard();
                self.options.number = cfg.number;
                self.options.relativenumber = cfg.relativenumber;
                self.options.inline_diagnostics = cfg.diagnostics;
                self.options.scrolloff = cfg.scrolloff;
                self.options.explorer_position = cfg.explorer.position;
                self.update_config = cfg.update.clone();
                self.vim.tabstop = cfg.tabstop.clamp(1, 16);
                let (overrides, unknown) = cfg.lsp_overrides();
                self.lsp_configs = cfg.lsp;
                self.lsp.set_overrides(overrides);
                if let Some(e) = init_err {
                    self.status_message =
                        format!("Failed to create default config ({}): {e}", path.display());
                } else if !unknown.is_empty() {
                    self.status_message = format!(
                        "Config warning: unknown [lsp.*] language(s): {}",
                        unknown.join(", ")
                    );
                }
            }
            Err(e) => {
                self.status_message = format!("Config error ({}): {e}", path.display());
            }
        }
        self.config_path = Some(path);
    }

    fn current_config(&self) -> Config {
        Config {
            theme: self.theme.name.to_string(),
            clipboard: if self.vim.registers.unnamed_clipboard {
                "unnamedplus".to_string()
            } else {
                String::new()
            },
            number: self.options.number,
            relativenumber: self.options.relativenumber,
            diagnostics: self.options.inline_diagnostics,
            tabstop: self.vim.tabstop,
            scrolloff: self.options.scrolloff,
            explorer: ExplorerConfig {
                position: self.options.explorer_position,
            },
            update: self.update_config.clone(),
            lsp: self.lsp_configs.clone(),
        }
    }

    fn persist_config(&mut self) {
        let Some(path) = self.config_path.clone() else {
            return;
        };
        if let Err(e) = self.current_config().save(&path) {
            self.status_message = format!("Failed to save config ({}): {e}", path.display());
        }
    }

    /// Attach the async channel used for background update checks and installations.
    pub fn set_update_sender(&mut self, tx: mpsc::UnboundedSender<UpdateEvent>) {
        self.update_tx = Some(tx);
    }

    /// Spawn a non-blocking startup update check if enabled in `config.toml`
    /// and not suppressed via `VELIX_NO_UPDATE_CHECK=1`.
    pub fn spawn_startup_update_check(&self) {
        if !self.update_config.check || updater::env_disables_update_check() {
            return;
        }
        let Some(tx) = self.update_tx.clone() else {
            return;
        };
        let cfg = self.update_config.clone();
        tokio::spawn(async move {
            let result = updater::check_for_update(&cfg, false)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::CheckFinished {
                manual: false,
                install_if_available: cfg.auto_install,
                force: false,
                result,
            });
        });
    }

    fn trigger_update(&mut self, check_only: bool, force: bool) {
        if self.update_in_progress {
            self.status_message = "Update is already in progress...".into();
            return;
        }
        let Some(tx) = self.update_tx.clone() else {
            self.status_message = "Updater is unavailable in this session".into();
            return;
        };
        self.update_in_progress = true;
        self.status_message = if check_only {
            "Checking for Velix updates...".into()
        } else {
            "Checking for Velix updates to install...".into()
        };
        let cfg = self.update_config.clone();
        tokio::spawn(async move {
            let result = updater::check_for_update(&cfg, true)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::CheckFinished {
                manual: true,
                install_if_available: !check_only,
                force,
                result,
            });
        });
    }

    fn spawn_install(&mut self, release: ReleaseInfo, automatic: bool) {
        let Some(tx) = self.update_tx.clone() else {
            self.update_in_progress = false;
            return;
        };
        self.update_in_progress = true;
        let tag = release.tag_name.clone();
        self.status_message = if automatic {
            format!("Updating Velix to {tag} in background...")
        } else {
            format!("Installing Velix {tag}...")
        };
        tokio::spawn(async move {
            let result = updater::install_release(&release)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::InstallFinished {
                target_tag: tag,
                automatic,
                result,
            });
        });
    }

    /// Process results from background update check/install tasks.
    pub fn handle_update_event(&mut self, event: UpdateEvent) {
        match event {
            UpdateEvent::CheckFinished {
                manual,
                install_if_available,
                force,
                result,
            } => {
                if manual {
                    self.update_in_progress = false;
                }
                match result {
                    Ok(CheckOutcome::UpdateAvailable { current, latest }) => {
                        self.available_update = Some(latest.clone());
                        if install_if_available {
                            if !self.update_in_progress {
                                self.spawn_install(latest, !manual);
                            }
                        } else {
                            self.status_message = format!(
                                "Update available: {} (current: v{current}) — run :update or velix --update",
                                latest.tag_name
                            );
                        }
                    }
                    Ok(CheckOutcome::UpToDate { current, latest }) => {
                        self.available_update = None;
                        if manual && install_if_available && force {
                            if let Some(rel) = latest {
                                self.spawn_install(rel, false);
                            } else {
                                self.status_message =
                                    "No release found on GitHub to reinstall".into();
                            }
                        } else if manual {
                            self.status_message = format!("Velix is up to date (v{current})");
                        }
                    }
                    Err(err) => {
                        if manual {
                            self.status_message = format!("Update check failed: {err}");
                        }
                    }
                }
            }
            UpdateEvent::InstallFinished {
                target_tag,
                automatic,
                result,
            } => {
                self.update_in_progress = false;
                match result {
                    Ok(report) => {
                        self.available_update = None;
                        self.status_message = format!(
                            "Updated Velix to {} ({}) — restart velix to apply",
                            report.tag,
                            report.method.short_label()
                        );
                    }
                    Err(err) => {
                        let prefix = if automatic { "Auto-update" } else { "Update" };
                        self.status_message = format!("{prefix} to {target_tag} failed: {err}");
                    }
                }
            }
        }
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
        let abs = normalize_path(path, &self.root_dir);
        if let Some(existing) = self
            .documents
            .iter()
            .find(|d| d.path.as_deref() == Some(abs.as_path()))
        {
            return Ok(existing.id);
        }
        let id = self.alloc_doc_id();
        let mut doc = Document::open(id, &abs)?;
        if self.macro_active {
            doc.begin_undo_block();
            self.macro_synced.push((id, doc.version));
        }
        let lang = doc.language;
        let version = doc.version;
        let text = doc.text.to_string();
        self.documents.push(doc);

        // Auto-start LSP server for this language if installed
        if let Some(client) = self.lsp.ensure_client(lang, Some(&abs)) {
            client.did_open(&abs, lang.lsp_language_id_for_path(&abs), version, &text);
        }
        Ok(id)
    }

    pub fn open_in_active_pane(&mut self, path: &Path, line: Option<usize>, utf16_col: Option<usize>) {
        match self.open_or_find_doc(path) {
            Ok(doc_id) => {
                let switched = self.panes[self.active_pane].doc_id != doc_id;
                self.panes[self.active_pane].doc_id = doc_id;
                if switched {
                    self.panes[self.active_pane].scroll_row = 0;
                    self.panes[self.active_pane].scroll_col = 0;
                }
                if let Some(target_line) = line {
                    if let Some(doc) = self.doc_by_id_mut(doc_id) {
                        let slice = doc.text.slice(..);
                        let total = movement::effective_line_count(slice);
                        let l = target_line.min(total.saturating_sub(1));
                        let ls = doc.text.line_to_char(l);
                        let llen = movement::line_len_no_newline(slice, l);
                        let char_col = utf16_col
                            .map(|u16_c| utf16_col_to_char(slice.line(l), u16_c))
                            .unwrap_or(0)
                            .min(llen.saturating_sub(1));
                        doc.selection = Selection::point(ls + char_col);
                    }
                }
                self.ensure_cursor_visible(self.active_pane);
                self.status_message = format!("Opened {}", path.display());
            }
            Err(e) => {
                self.fail(format!("Failed to open {}: {e}", path.display()));
            }
        }
    }

    pub fn handle_crossterm_key(&mut self, ct_key: CtKeyEvent) {
        if self.macro_running() {
            let ctrl = ct_key.modifiers.contains(KeyModifiers::CONTROL);
            if ctrl && ct_key.code == CtKeyCode::Char('c') {
                self.interrupt_macro();
            } else {
                self.typeahead.push_back(ct_key);
            }
            return;
        }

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

        // 3. Focused File Explorer sidebar
        if self.explorer_open && self.explorer_focused {
            self.handle_explorer_key(ct_key);
            return;
        }

        // 4. LSP Completion menu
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

        let prev_version = self.active_doc().version;
        let doc_id = self.active_doc_id();
        let effects = self.vim.handle_key(find_doc(&mut self.documents, doc_id), key);
        self.sync_lsp_change(doc_id, prev_version);
        self.finish_key(effects);

        if self.macro_running() {
            self.step_macro();
        }
    }

    /// Carry out what the engine asked for after a key or a paste.
    fn finish_key(&mut self, effects: Vec<EditorEffect>) {
        let failed = self.vim.take_failed();
        for eff in effects {
            self.apply_effect(eff);
        }
        if failed {
            self.macro_frames.clear();
        }
        self.ensure_cursor_visible(self.active_pane);
    }

    /// Report a refused or failed command. It also ends a running macro, whose next keys
    /// assume that the command worked.
    fn fail(&mut self, message: impl Into<String>) {
        self.status_message = message.into();
        self.macro_frames.clear();
    }

    pub fn macro_running(&self) -> bool {
        !self.macro_frames.is_empty()
    }

    fn start_macro(&mut self, keys: Vec<KeyEvent>, count: usize) {
        if keys.is_empty() || count == 0 {
            return;
        }
        if !self.macro_active {
            self.macro_active = true;
            self.macro_synced = self.documents.iter().map(|d| (d.id, d.version)).collect();
            for doc in &mut self.documents {
                doc.begin_undo_block();
            }
        }
        self.macro_frames.push(MacroFrame {
            keys,
            next: 0,
            passes_left: count,
        });
    }

    fn next_macro_key(&mut self) -> Option<KeyEvent> {
        let frame = self.macro_frames.last_mut()?;
        let key = frame.keys[frame.next];
        frame.next += 1;
        if frame.next == frame.keys.len() {
            frame.next = 0;
            frame.passes_left -= 1;
            // Dropped before the key is played, so a macro ending in `@a` does not pile up.
            if frame.passes_left == 0 {
                self.macro_frames.pop();
            }
        }
        Some(key)
    }

    /// Play the running macro for one time slice.
    pub fn step_macro(&mut self) {
        let deadline = Instant::now() + MACRO_SLICE;
        while let Some(key) = self.next_macro_key() {
            let doc_id = self.active_doc_id();
            let effects = self.vim.replay_key(find_doc(&mut self.documents, doc_id), key);
            // Servers get the edits in one go, but before they are asked about them.
            if effects.iter().any(|e| {
                !matches!(e, EditorEffect::StatusMessage(_) | EditorEffect::PlayMacro { .. })
            }) {
                self.sync_macro_edits();
            }
            self.finish_key(effects);
            if self.should_quit || self.picker.is_some() || self.help_popup || self.explorer_focused
            {
                self.macro_frames.clear();
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        if !self.macro_running() {
            self.finish_macro();
        }
    }

    fn sync_macro_edits(&mut self) {
        let mut synced = std::mem::take(&mut self.macro_synced);
        for (id, version) in &mut synced {
            self.sync_lsp_change(*id, *version);
            if let Some(doc) = self.doc_by_id(*id) {
                *version = doc.version;
            }
        }
        self.macro_synced = synced;
    }

    fn finish_macro(&mut self) {
        self.sync_macro_edits();
        self.macro_active = false;
        for doc in &mut self.documents {
            doc.end_undo_block();
        }
        while !self.macro_running() {
            let Some(key) = self.typeahead.pop_front() else {
                break;
            };
            self.handle_crossterm_key(key);
        }
    }

    fn interrupt_macro(&mut self) {
        self.macro_frames.clear();
        self.typeahead.clear();
        // Leaves Insert mode if the macro was in the middle of typing.
        let doc_id = self.active_doc_id();
        let effects = self
            .vim
            .replay_key(find_doc(&mut self.documents, doc_id), KeyEvent::ctrl('c'));
        self.finish_key(effects);
        self.finish_macro();
        self.status_message = "Macro interrupted".into();
    }

    /// Text pasted into the terminal (bracketed paste).
    pub fn handle_paste(&mut self, text: &str) {
        if self.help_popup {
            return;
        }
        if self.macro_running() {
            self.status_message = "Paste ignored while a macro is running".into();
            return;
        }
        if let Some(p) = self.picker.as_mut() {
            p.query.extend(text.chars().take_while(|c| !matches!(c, '\r' | '\n')));
            p.update_query();
            return;
        }
        if self.explorer_open && self.explorer_focused {
            if let Some(ex) = self.explorer.as_mut() {
                let is_filter = matches!(ex.prompt, Some(ExplorerPrompt::Filter { .. }));
                if let Some(prompt) = ex.prompt.as_mut() {
                    let line: String = text
                        .chars()
                        .take_while(|c| !matches!(c, '\r' | '\n'))
                        .collect();
                    prompt.input_mut().push_str(&line);
                    if is_filter {
                        if let Some(ExplorerPrompt::Filter { input }) = &ex.prompt {
                            ex.filter = input.clone();
                        }
                        ex.refresh();
                    }
                }
            }
            return;
        }
        self.completion_popup = None;
        self.hover_popup = None;

        let doc_id = self.active_doc_id();
        let prev_version = self.active_doc().version;
        let effects = self
            .vim
            .handle_paste(find_doc(&mut self.documents, doc_id), text);
        self.sync_lsp_change(doc_id, prev_version);
        self.finish_key(effects);
    }

    /// Send a document to its language server if it changed since `prev_version`.
    fn sync_lsp_change(&self, doc_id: DocumentId, prev_version: i32) {
        let Some(doc) = self.doc_by_id(doc_id) else {
            return;
        };
        if doc.version == prev_version {
            return;
        }
        if let (Some(path), Some(client)) = (&doc.path, self.lsp.get(doc.language)) {
            client.did_change(path, doc.version, &doc.text.to_string());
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
                    let text = doc.text.clone();
                    let prefix_len = |r: Range| {
                        text.chars_at(r.head.min(text.len_chars()))
                            .reversed()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .count()
                    };
                    let typed = prefix_len(doc.selection.primary());
                    // Replace the identifier typed so far, not just insert after it.
                    let tx = Transaction::change_by_selection(&doc.text, &doc.selection, |r| {
                        let end = r.head.min(text.len_chars());
                        (end - prefix_len(r), end, Some(cand.insert_text.clone()))
                    });
                    let cursors = doc.selection.clone().transform(|r| {
                        Range::point(tx.changes.map_pos(r.head, Assoc::After))
                    });
                    doc.commit(tx.with_selection(cursors));
                    self.vim.record_replacement(typed, &cand.insert_text);
                    self.sync_lsp_change(self.active_doc_id(), prev_version);
                }
                true
            }
            _ => {
                self.completion_popup = None;
                false
            }
        }
    }

    pub fn toggle_explorer(&mut self) {
        if self.explorer_open {
            self.close_explorer();
        } else {
            self.open_explorer(None);
        }
    }

    pub fn open_explorer(&mut self, target: Option<&Path>) {
        let mut reveal_target: Option<PathBuf> = None;
        let requested_root: Option<PathBuf> = if let Some(raw) = target {
            let abs = normalize_path(raw, &self.root_dir);
            if abs.is_dir() {
                Some(abs)
            } else if abs.exists() {
                reveal_target = Some(abs.clone());
                abs.parent().map(Path::to_path_buf)
            } else {
                self.fail(format!("Directory not found: {}", raw.display()));
                return;
            }
        } else {
            reveal_target = self.active_doc().path.clone();
            None
        };

        let root_for_new = requested_root
            .clone()
            .unwrap_or_else(|| self.root_dir.clone());
        let ex = self
            .explorer
            .get_or_insert_with(|| ExplorerState::new(root_for_new));
        if let Some(new_root) = requested_root {
            if ex.root_dir != new_root {
                ex.set_root(new_root);
            } else {
                ex.refresh();
            }
        } else {
            ex.refresh();
        }
        ex.prompt = None;
        ex.pending_g = false;
        ex.pending_ctrl_w = false;

        if let Some(ref file) = reveal_target {
            ex.reveal_path(file);
        }

        self.hover_popup = None;
        self.completion_popup = None;
        self.explorer_open = true;
        self.explorer_focused = true;
        self.status_message = format!("Explorer: {}", ex.root_dir.display());
    }

    pub fn close_explorer(&mut self) {
        self.explorer_open = false;
        self.explorer_focused = false;
        if let Some(ex) = self.explorer.as_mut() {
            ex.prompt = None;
            ex.pending_g = false;
            ex.pending_ctrl_w = false;
        }
    }

    fn open_in_split(&mut self, path: &Path, axis: SplitAxis) {
        self.split_axis = axis;
        let clone = self.panes[self.active_pane].clone();
        self.panes.push(clone);
        self.active_pane = self.panes.len() - 1;
        self.open_in_active_pane(path, None, None);
    }

    fn update_open_buffers_after_rename(&mut self, old_path: &Path, new_path: &Path) {
        let mut lsp_updates: Vec<(LanguageId, PathBuf, LanguageId, PathBuf, i32, String)> =
            Vec::new();
        for doc in &mut self.documents {
            let Some(doc_path) = doc.path.clone() else {
                continue;
            };
            let Ok(suffix) = doc_path.strip_prefix(old_path) else {
                continue;
            };
            let updated_path = if suffix.as_os_str().is_empty() {
                new_path.to_path_buf()
            } else {
                new_path.join(suffix)
            };
            let old_lang = doc.language;
            let new_lang = LanguageId::from_path(&updated_path);
            doc.path = Some(updated_path.clone());
            if new_lang != old_lang {
                doc.language = new_lang;
                doc.syntax = Syntax::new(new_lang, &doc.text);
            }
            lsp_updates.push((
                old_lang,
                doc_path,
                new_lang,
                updated_path,
                doc.version,
                doc.text.to_string(),
            ));
        }
        for (old_lang, old_p, new_lang, new_p, version, text) in lsp_updates {
            if let Some(client) = self.lsp.get(old_lang) {
                client.did_close(&old_p);
            }
            if let Some(client) = self.lsp.ensure_client(new_lang, Some(&new_p)) {
                client.did_open(&new_p, new_lang.lsp_language_id_for_path(&new_p), version, &text);
            }
        }
    }

    fn handle_explorer_key(&mut self, key: CtKeyEvent) {
        let has_prompt = self
            .explorer
            .as_ref()
            .map(|e| e.prompt.is_some())
            .unwrap_or(false);
        if has_prompt {
            self.handle_explorer_prompt_key(key);
            return;
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);

        let pending_ctrl_w = self
            .explorer
            .as_ref()
            .map(|e| e.pending_ctrl_w)
            .unwrap_or(false);
        if pending_ctrl_w {
            if let Some(ex) = self.explorer.as_mut() {
                ex.pending_ctrl_w = false;
            }
            match (self.options.explorer_position, key.code) {
                (
                    ExplorerPosition::Left,
                    CtKeyCode::Char('l') | CtKeyCode::Char('w') | CtKeyCode::Right,
                ) => {
                    self.explorer_focused = false;
                    self.active_pane = 0;
                }
                (
                    ExplorerPosition::Right,
                    CtKeyCode::Char('h') | CtKeyCode::Char('w') | CtKeyCode::Left,
                ) => {
                    self.explorer_focused = false;
                    self.active_pane = self.panes.len().saturating_sub(1);
                }
                (_, CtKeyCode::Char('q') | CtKeyCode::Char('c')) => {
                    self.close_explorer();
                }
                _ => {}
            }
            return;
        }

        let pending_g = self
            .explorer
            .as_ref()
            .map(|e| e.pending_g)
            .unwrap_or(false);
        if pending_g {
            if let Some(ex) = self.explorer.as_mut() {
                ex.pending_g = false;
                if !ctrl && key.code == CtKeyCode::Char('g') {
                    ex.jump_top();
                    return;
                }
            }
        }

        if ctrl {
            match key.code {
                CtKeyCode::Char('w') => {
                    if let Some(ex) = self.explorer.as_mut() {
                        ex.pending_ctrl_w = true;
                    }
                }
                CtKeyCode::Char('d') => {
                    if let Some(ex) = self.explorer.as_mut() {
                        ex.scroll_half_page(true);
                    }
                }
                CtKeyCode::Char('u') => {
                    if let Some(ex) = self.explorer.as_mut() {
                        ex.scroll_half_page(false);
                    }
                }
                CtKeyCode::Char('l') if self.options.explorer_position == ExplorerPosition::Left => {
                    self.explorer_focused = false;
                    self.active_pane = 0;
                }
                CtKeyCode::Char('h') if self.options.explorer_position == ExplorerPosition::Right => {
                    self.explorer_focused = false;
                    self.active_pane = self.panes.len().saturating_sub(1);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            CtKeyCode::Char('j') | CtKeyCode::Down => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.move_by(1);
                }
            }
            CtKeyCode::Char('k') | CtKeyCode::Up => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.move_by(-1);
                }
            }
            CtKeyCode::PageDown => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.scroll_half_page(true);
                }
            }
            CtKeyCode::PageUp => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.scroll_half_page(false);
                }
            }
            CtKeyCode::Char('g') => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.pending_g = true;
                }
            }
            CtKeyCode::Char('G') => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.jump_bottom();
                }
            }
            CtKeyCode::Enter | CtKeyCode::Char('o') => {
                let sel = self
                    .explorer
                    .as_ref()
                    .and_then(|e| e.selected_entry().cloned());
                if let Some(entry) = sel {
                    if entry.is_dir {
                        if let Some(ex) = self.explorer.as_mut() {
                            ex.toggle_dir_selected();
                        }
                    } else {
                        self.open_in_active_pane(&entry.path, None, None);
                        self.explorer_focused = false;
                    }
                }
            }
            CtKeyCode::Char('l') | CtKeyCode::Right => {
                let sel = self
                    .explorer
                    .as_ref()
                    .and_then(|e| e.selected_entry().cloned());
                if let Some(entry) = sel {
                    if entry.is_dir {
                        if let Some(ex) = self.explorer.as_mut() {
                            ex.expand_selected_dir();
                        }
                    } else {
                        self.open_in_active_pane(&entry.path, None, None);
                        self.explorer_focused = false;
                    }
                }
            }
            CtKeyCode::Char('h') | CtKeyCode::Left => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.collapse_or_parent();
                }
            }
            CtKeyCode::Char(' ') => {
                let sel = self
                    .explorer
                    .as_ref()
                    .and_then(|e| e.selected_entry().cloned());
                if let Some(entry) = sel {
                    if entry.is_dir {
                        if let Some(ex) = self.explorer.as_mut() {
                            ex.toggle_dir_selected();
                        }
                    } else {
                        self.open_in_active_pane(&entry.path, None, None);
                    }
                }
            }
            CtKeyCode::Char('p') => {
                let sel = self
                    .explorer
                    .as_ref()
                    .and_then(|e| e.selected_entry().cloned());
                if let Some(entry) = sel {
                    if !entry.is_dir {
                        self.open_in_active_pane(&entry.path, None, None);
                    }
                }
            }
            CtKeyCode::Char('v') => {
                let sel = self
                    .explorer
                    .as_ref()
                    .and_then(|e| e.selected_entry().cloned());
                if let Some(entry) = sel {
                    if !entry.is_dir {
                        self.open_in_split(&entry.path, SplitAxis::Vertical);
                        self.explorer_focused = false;
                    }
                }
            }
            CtKeyCode::Char('s') => {
                let sel = self
                    .explorer
                    .as_ref()
                    .and_then(|e| e.selected_entry().cloned());
                if let Some(entry) = sel {
                    if !entry.is_dir {
                        self.open_in_split(&entry.path, SplitAxis::Horizontal);
                        self.explorer_focused = false;
                    }
                }
            }
            CtKeyCode::Char('a') => {
                if let Some(ex) = self.explorer.as_mut() {
                    let base_dir = ex.target_dir_for_create();
                    ex.prompt = Some(ExplorerPrompt::Create {
                        base_dir,
                        input: String::new(),
                    });
                }
            }
            CtKeyCode::Char('r') => {
                if let Some(ex) = self.explorer.as_mut() {
                    if let Some(entry) = ex.selected_entry().cloned() {
                        let base_name = entry
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&entry.name)
                            .to_string();
                        ex.prompt = Some(ExplorerPrompt::Rename {
                            target: entry.path,
                            input: base_name,
                        });
                    }
                }
            }
            CtKeyCode::Char('d') => {
                if let Some(ex) = self.explorer.as_mut() {
                    if let Some(entry) = ex.selected_entry().cloned() {
                        ex.prompt = Some(ExplorerPrompt::Delete {
                            target: entry.path,
                            is_dir: entry.is_dir,
                            input: String::new(),
                        });
                    }
                }
            }
            CtKeyCode::Char('y') | CtKeyCode::Char('Y') => {
                let absolute = key.code == CtKeyCode::Char('Y');
                let copied = self.explorer.as_ref().and_then(|ex| {
                    ex.selected_entry().map(|e| {
                        if absolute {
                            e.path.display().to_string()
                        } else {
                            ex.relative_display(&e.path)
                        }
                    })
                });
                if let Some(path_str) = copied {
                    self.vim.registers.write(
                        Some('+'),
                        RegisterContent::single(path_str.clone(), false),
                        true,
                    );
                    if let Some(err) = self.vim.registers.take_error() {
                        self.status_message = format!("Copied '{path_str}' (clipboard: {err})");
                    } else {
                        self.status_message = format!("Copied path: {path_str}");
                    }
                }
            }
            CtKeyCode::Char('/') => {
                if let Some(ex) = self.explorer.as_mut() {
                    let current = ex.filter.clone();
                    ex.prompt = Some(ExplorerPrompt::Filter { input: current });
                }
            }
            CtKeyCode::Char('H') | CtKeyCode::Char('.') => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.toggle_hidden();
                    self.status_message = if ex.show_hidden {
                        "Explorer: showing hidden files".into()
                    } else {
                        "Explorer: hiding dotfiles".into()
                    };
                }
            }
            CtKeyCode::Char('R') => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.refresh();
                    self.status_message = "Explorer refreshed".into();
                }
            }
            CtKeyCode::Char('-') | CtKeyCode::Backspace => {
                if let Some(ex) = self.explorer.as_mut() {
                    if ex.go_parent() {
                        self.status_message = format!("Explorer root: {}", ex.root_dir.display());
                    }
                }
            }
            CtKeyCode::Char('C') => {
                if let Some(ex) = self.explorer.as_mut() {
                    if let Some(entry) = ex.selected_entry().cloned() {
                        if entry.is_dir {
                            ex.set_root(entry.path);
                            self.status_message =
                                format!("Explorer root: {}", ex.root_dir.display());
                        }
                    }
                }
            }
            CtKeyCode::Char('<') => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.resize_width(-4);
                }
            }
            CtKeyCode::Char('>') => {
                if let Some(ex) = self.explorer.as_mut() {
                    ex.resize_width(4);
                }
            }
            CtKeyCode::Esc => {
                let cleared_filter = if let Some(ex) = self.explorer.as_mut() {
                    if !ex.filter.is_empty() {
                        ex.filter.clear();
                        ex.refresh();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if cleared_filter {
                    self.status_message = "Explorer filter cleared".into();
                } else {
                    self.explorer_focused = false;
                }
            }
            CtKeyCode::Char('q') => {
                self.close_explorer();
            }
            CtKeyCode::Char('?') => {
                self.help_popup = true;
            }
            CtKeyCode::Char(':') => {
                // Allow typing Ex commands (like :q or :w) directly from the explorer
                self.explorer_focused = false;
                self.handle_crossterm_key(key);
            }
            _ => {}
        }
    }

    fn handle_explorer_prompt_key(&mut self, key: CtKeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            CtKeyCode::Esc => {
                if let Some(ex) = self.explorer.as_mut() {
                    let was_filter = matches!(ex.prompt, Some(ExplorerPrompt::Filter { .. }));
                    ex.prompt = None;
                    if was_filter && !ex.filter.is_empty() {
                        ex.filter.clear();
                        ex.refresh();
                    }
                }
                self.status_message = "Cancelled".into();
            }
            CtKeyCode::Enter => {
                let prompt = self.explorer.as_mut().and_then(|ex| ex.prompt.take());
                let Some(prompt) = prompt else {
                    return;
                };
                match prompt {
                    ExplorerPrompt::Create { base_dir, input } => {
                        let res = self
                            .explorer
                            .as_mut()
                            .map(|ex| ex.create_entry(&base_dir, &input));
                        match res {
                            Some(Ok((path, is_dir))) => {
                                let rel = self
                                    .explorer
                                    .as_ref()
                                    .map(|ex| ex.relative_display(&path))
                                    .unwrap_or_else(|| path.display().to_string());
                                if is_dir {
                                    self.status_message = format!("Created directory {rel}/");
                                } else {
                                    self.open_in_active_pane(&path, None, None);
                                    self.explorer_focused = false;
                                    self.status_message = format!("Created {rel}");
                                }
                            }
                            Some(Err(e)) => {
                                self.status_message = format!("Create failed: {e}");
                            }
                            None => {}
                        }
                    }
                    ExplorerPrompt::Rename { target, input } => {
                        let res = self
                            .explorer
                            .as_mut()
                            .map(|ex| ex.rename_entry(&target, &input));
                        match res {
                            Some(Ok((old_path, new_path))) => {
                                self.update_open_buffers_after_rename(&old_path, &new_path);
                                let rel = self
                                    .explorer
                                    .as_ref()
                                    .map(|ex| ex.relative_display(&new_path))
                                    .unwrap_or_else(|| new_path.display().to_string());
                                self.status_message = format!("Renamed to {rel}");
                            }
                            Some(Err(e)) => {
                                self.status_message = format!("Rename failed: {e}");
                            }
                            None => {}
                        }
                    }
                    ExplorerPrompt::Delete { target, input, .. } => {
                        let confirmed =
                            matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes");
                        if !confirmed {
                            self.status_message = "Delete cancelled".into();
                            return;
                        }
                        let name = self
                            .explorer
                            .as_ref()
                            .map(|ex| ex.relative_display(&target))
                            .unwrap_or_else(|| target.display().to_string());
                        let res = self.explorer.as_mut().map(|ex| ex.delete_entry(&target));
                        match res {
                            Some(Ok(())) => {
                                self.status_message = format!("Deleted {name}");
                            }
                            Some(Err(e)) => {
                                self.status_message = format!("Delete failed: {e}");
                            }
                            None => {}
                        }
                    }
                    ExplorerPrompt::Filter { input } => {
                        if let Some(ex) = self.explorer.as_mut() {
                            ex.filter = input;
                            ex.refresh();
                            self.status_message = if ex.filter.trim().is_empty() {
                                "Explorer filter cleared".into()
                            } else {
                                format!(
                                    "Explorer filter '{}' ({} matches)",
                                    ex.filter,
                                    ex.entries.len()
                                )
                            };
                        }
                    }
                }
            }
            CtKeyCode::Backspace => {
                if let Some(ex) = self.explorer.as_mut() {
                    let is_filter = matches!(ex.prompt, Some(ExplorerPrompt::Filter { .. }));
                    if let Some(prompt) = ex.prompt.as_mut() {
                        prompt.input_mut().pop();
                    }
                    if is_filter {
                        if let Some(ExplorerPrompt::Filter { input }) = &ex.prompt {
                            ex.filter = input.clone();
                        }
                        ex.refresh();
                    }
                }
            }
            CtKeyCode::Char('u') if ctrl => {
                if let Some(ex) = self.explorer.as_mut() {
                    let is_filter = matches!(ex.prompt, Some(ExplorerPrompt::Filter { .. }));
                    if let Some(prompt) = ex.prompt.as_mut() {
                        prompt.input_mut().clear();
                    }
                    if is_filter {
                        ex.filter.clear();
                        ex.refresh();
                    }
                }
            }
            CtKeyCode::Char(c) if !ctrl => {
                if let Some(ex) = self.explorer.as_mut() {
                    let is_filter = matches!(ex.prompt, Some(ExplorerPrompt::Filter { .. }));
                    if let Some(prompt) = ex.prompt.as_mut() {
                        prompt.input_mut().push(c);
                    }
                    if is_filter {
                        if let Some(ExplorerPrompt::Filter { input }) = &ex.prompt {
                            ex.filter = input.clone();
                        }
                        ex.refresh();
                    }
                }
            }
            _ => {}
        }
    }

    fn apply_effect(&mut self, effect: EditorEffect) {
        match effect {
            EditorEffect::StatusMessage(msg) => self.status_message = msg,
            EditorEffect::OpenFilePicker => {
                self.picker = Some(PickerState::files(self.root_dir.clone()));
            }
            EditorEffect::ToggleFileExplorer => {
                self.toggle_explorer();
            }
            EditorEffect::OpenFileExplorer { path } => {
                self.open_explorer(path.as_deref().map(Path::new));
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
                let path_override = path.map(|p| normalize_path(Path::new(&p), &self.root_dir));
                let other_path = path_override
                    .as_deref()
                    .filter(|&target| self.active_doc().path.as_deref() != Some(target));
                if !force {
                    if let Some(target) = other_path {
                        if target.exists() {
                            let message =
                                format!("{} exists (use :w! to overwrite)", target.display());
                            self.fail(message);
                            return;
                        }
                    } else if self.active_doc_mut().check_disk() == DiskStatus::Changed {
                        self.fail(conflict_message(self.active_doc()));
                        return;
                    }
                }
                let save_res = self.active_doc_mut().save(path_override);
                match save_res {
                    Ok(saved_path) => {
                        let canonical = normalize_path(&saved_path, &self.root_dir);
                        self.active_doc_mut().path = Some(canonical.clone());
                        let (lang, version, text) = {
                            let doc = self.active_doc();
                            (doc.language, doc.version, doc.text.to_string())
                        };
                        if let Some(client) = self.lsp.ensure_client(lang, Some(&canonical)) {
                            if !client.is_open(&canonical) {
                                client.did_open(
                                    &canonical,
                                    lang.lsp_language_id_for_path(&canonical),
                                    version,
                                    &text,
                                );
                            }
                            client.did_save(&canonical, &text);
                        }
                        if self.explorer_open {
                            if let Some(ex) = self.explorer.as_mut() {
                                ex.refresh();
                            }
                        }
                        self.status_message = format!("Written {}", canonical.display());
                        if quit {
                            if self.panes.len() > 1 {
                                self.panes.remove(self.active_pane);
                                if self.active_pane >= self.panes.len() {
                                    self.active_pane = self.panes.len() - 1;
                                }
                            } else {
                                match self.documents.iter().find(|d| d.is_modified()) {
                                    Some(unsaved) => {
                                        let message = format!(
                                            "Written, but {} has unsaved changes (:wqa to save all, or :qa! to discard)",
                                            unsaved.display_name()
                                        );
                                        self.fail(message);
                                    }
                                    None => self.should_quit = true,
                                }
                            }
                        }
                    }
                    Err(e) => self.fail(format!("Save error: {e}")),
                }
            }
            EditorEffect::SaveAll { quit, force } => {
                let modified_ids: Vec<DocumentId> = self
                    .documents
                    .iter()
                    .filter(|d| d.is_modified())
                    .map(|d| d.id)
                    .collect();

                let mut written = 0usize;
                let mut last_saved: Option<PathBuf> = None;
                let mut first_error: Option<String> = None;

                for id in modified_ids {
                    let check = {
                        let Some(doc) = self.doc_by_id_mut(id) else {
                            continue;
                        };
                        if doc.path.is_none() {
                            Err("No file name for [No Name] (use :w <filename> or :qa! to discard)".to_string())
                        } else if !force && doc.check_disk() == DiskStatus::Changed {
                            Err(conflict_message(doc))
                        } else {
                            Ok(())
                        }
                    };
                    if let Err(msg) = check {
                        if first_error.is_none() {
                            first_error = Some(msg);
                        }
                        continue;
                    }
                    let save_res = match self.doc_by_id_mut(id) {
                        Some(doc) => doc.save(None),
                        None => continue,
                    };
                    match save_res {
                        Ok(saved_path) => {
                            let canonical = normalize_path(&saved_path, &self.root_dir);
                            let (lang, version, text) = {
                                let Some(doc) = self.doc_by_id_mut(id) else {
                                    continue;
                                };
                                doc.path = Some(canonical.clone());
                                (doc.language, doc.version, doc.text.to_string())
                            };
                            if let Some(client) = self.lsp.ensure_client(lang, Some(&canonical)) {
                                if !client.is_open(&canonical) {
                                    client.did_open(
                                        &canonical,
                                        lang.lsp_language_id_for_path(&canonical),
                                        version,
                                        &text,
                                    );
                                }
                                client.did_save(&canonical, &text);
                            }
                            written += 1;
                            last_saved = Some(canonical);
                        }
                        Err(e) => {
                            let name = self
                                .doc_by_id(id)
                                .map(|d| d.display_name())
                                .unwrap_or_else(|| "[No Name]".to_string());
                            if first_error.is_none() {
                                first_error = Some(format!("Save error ({name}): {e}"));
                            }
                        }
                    }
                }

                if written > 0 && self.explorer_open {
                    if let Some(ex) = self.explorer.as_mut() {
                        ex.refresh();
                    }
                }

                if let Some(err) = first_error {
                    if written > 0 {
                        self.fail(format!("Written {written} buffer(s), but failed: {err}"));
                    } else {
                        self.fail(err);
                    }
                } else {
                    self.status_message = match (written, last_saved) {
                        (0, _) => "All buffers already saved".into(),
                        (1, Some(p)) => format!("Written {}", p.display()),
                        (n, _) => format!("Written {n} buffers"),
                    };
                    if quit {
                        self.should_quit = true;
                    }
                }
            }
            EditorEffect::Quit { force } => {
                if self.panes.len() > 1 {
                    self.panes.remove(self.active_pane);
                    if self.active_pane >= self.panes.len() {
                        self.active_pane = self.panes.len() - 1;
                    }
                } else if !force && self.documents.iter().any(|d| d.is_modified()) {
                    self.fail("Unsaved changes exist! Use :w/:wqa to save or :q!/:qa! to force quit.");
                } else {
                    self.should_quit = true;
                }
            }
            EditorEffect::QuitAll { force } => {
                if !force && self.documents.iter().any(|d| d.is_modified()) {
                    self.fail("Unsaved changes exist! Use :wqa to save all or :qa! to force quit.");
                } else {
                    self.should_quit = true;
                }
            }
            EditorEffect::EditFile(p) => {
                let target = normalize_path(Path::new(&p), &self.root_dir);
                if target.is_dir() {
                    self.open_explorer(Some(&target));
                } else {
                    self.open_in_active_pane(Path::new(&p), None, None);
                }
            }
            EditorEffect::Reload { force } => {
                if !force && self.active_doc().is_modified() {
                    self.fail("Buffer has unsaved changes (use :e! to discard them)");
                } else {
                    self.reload_doc(self.active_doc_id());
                }
            }
            EditorEffect::PlayMacro { keys, count } => self.start_macro(keys, count),
            EditorEffect::BufferNext => self.cycle_buffer(1),
            EditorEffect::BufferPrev => self.cycle_buffer(-1),
            EditorEffect::BufferDelete { force } => {
                if self.documents.len() <= 1 {
                    self.fail("Cannot close the last buffer (use :q)");
                    return;
                }
                let id = self.active_doc_id();
                if !force && self.active_doc().is_modified() {
                    self.fail("Buffer has unsaved changes (use :bd! to force)");
                    return;
                }
                let closed = self
                    .doc_by_id(id)
                    .and_then(|d| d.path.clone().map(|p| (d.language, p)));
                if let Some((lang, path)) = closed {
                    if let Some(client) = self.lsp.get(lang) {
                        client.did_close(&path);
                    }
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
                let focus_left_explorer = dir == WindowDir::Left
                    && self.explorer_open
                    && self.options.explorer_position == ExplorerPosition::Left
                    && (self.active_pane == 0 || self.split_axis == SplitAxis::Horizontal);
                let focus_right_explorer = dir == WindowDir::Right
                    && self.explorer_open
                    && self.options.explorer_position == ExplorerPosition::Right
                    && (self.active_pane + 1 >= self.panes.len()
                        || self.split_axis == SplitAxis::Horizontal);
                if focus_left_explorer || focus_right_explorer {
                    self.explorer_focused = true;
                } else if self.panes.len() > 1 {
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
                if self.explorer_open && self.active_pane + 1 >= self.panes.len() {
                    self.explorer_focused = true;
                } else if !self.panes.is_empty() {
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
            EditorEffect::SetOption { name, value } => {
                let mut changed = false;
                match name.as_str() {
                    "number" | "nu" => {
                        self.options.number = true;
                        changed = true;
                    }
                    "nonumber" | "nonu" => {
                        self.options.number = false;
                        changed = true;
                    }
                    "relativenumber" | "rnu" => {
                        self.options.relativenumber = true;
                        changed = true;
                    }
                    "norelativenumber" | "nornu" => {
                        self.options.relativenumber = false;
                        changed = true;
                    }
                    "diagnostics" => {
                        self.options.inline_diagnostics = true;
                        changed = true;
                    }
                    "nodiagnostics" => {
                        self.options.inline_diagnostics = false;
                        changed = true;
                    }
                    "clipboard" => match value.as_deref() {
                        None => {
                            self.status_message = format!(
                                "clipboard={}",
                                if self.vim.registers.unnamed_clipboard {
                                    "unnamedplus"
                                } else {
                                    ""
                                }
                            );
                        }
                        Some("unnamedplus" | "unnamed" | "" | "none") => {
                            self.status_message = format!(
                                "clipboard={}",
                                if self.vim.registers.unnamed_clipboard {
                                    "unnamedplus"
                                } else {
                                    ""
                                }
                            );
                            changed = true;
                        }
                        Some(v) => {
                            self.status_message = format!(
                                "Unknown clipboard value '{v}' (use unnamedplus or empty)"
                            );
                        }
                    },
                    "tabstop" | "ts" => {
                        if value.as_ref().and_then(|v| v.parse::<usize>().ok()).is_some() {
                            changed = true;
                        }
                        self.status_message = format!("tabstop={}", self.vim.tabstop);
                    }
                    "scrolloff" | "so" => {
                        if let Some(Ok(n)) = value.as_ref().map(|v| v.parse::<usize>()) {
                            self.options.scrolloff = n.min(50);
                            changed = true;
                        }
                        self.status_message = format!("scrolloff={}", self.options.scrolloff);
                    }
                    "explorer_position" | "explorer" => match value.as_deref() {
                        None => {
                            self.status_message = format!(
                                "explorer_position={}",
                                self.options.explorer_position.as_str()
                            );
                        }
                        Some(v) => {
                            if let Some(pos) = ExplorerPosition::from_str_opt(v) {
                                self.options.explorer_position = pos;
                                changed = true;
                                self.status_message =
                                    format!("explorer_position={}", pos.as_str());
                            } else {
                                self.status_message = format!(
                                    "Unknown explorer_position '{v}' (use left or right)"
                                );
                            }
                        }
                    },
                    "update_check" => match value.as_deref() {
                        None | Some("true" | "1" | "on") => {
                            self.update_config.check = true;
                            changed = true;
                            self.status_message = "update_check=true".into();
                        }
                        Some("false" | "0" | "off") => {
                            self.update_config.check = false;
                            changed = true;
                            self.status_message = "update_check=false".into();
                        }
                        Some(v) => {
                            self.status_message = format!("Unknown update_check '{v}' (use true or false)");
                        }
                    },
                    "noupdate_check" => {
                        self.update_config.check = false;
                        changed = true;
                        self.status_message = "update_check=false".into();
                    }
                    "auto_update" | "auto_install" => match value.as_deref() {
                        None | Some("true" | "1" | "on") => {
                            self.update_config.auto_install = true;
                            changed = true;
                            self.status_message = "auto_install=true".into();
                        }
                        Some("false" | "0" | "off") => {
                            self.update_config.auto_install = false;
                            changed = true;
                            self.status_message = "auto_install=false".into();
                        }
                        Some(v) => {
                            self.status_message = format!("Unknown auto_install '{v}' (use true or false)");
                        }
                    },
                    "noauto_update" | "noauto_install" => {
                        self.update_config.auto_install = false;
                        changed = true;
                        self.status_message = "auto_install=false".into();
                    }
                    "update_prerelease" => match value.as_deref() {
                        None | Some("true" | "1" | "on") => {
                            self.update_config.include_prerelease = true;
                            changed = true;
                            self.status_message = "update_prerelease=true".into();
                        }
                        Some("false" | "0" | "off") => {
                            self.update_config.include_prerelease = false;
                            changed = true;
                            self.status_message = "update_prerelease=false".into();
                        }
                        Some(v) => {
                            self.status_message = format!("Unknown update_prerelease '{v}' (use true or false)");
                        }
                    },
                    "noupdate_prerelease" => {
                        self.update_config.include_prerelease = false;
                        changed = true;
                        self.status_message = "update_prerelease=false".into();
                    }
                    _ => {
                        self.status_message = format!(
                            "Option '{name}'{} not recognized",
                            value.map(|v| format!("={v}")).unwrap_or_default()
                        );
                    }
                }
                if changed {
                    self.persist_config();
                }
            }
            EditorEffect::SetTheme(name) => {
                if let Some(t) = Theme::by_name(&name) {
                    self.status_message = format!("Theme switched to {}", t.name);
                    self.theme = t;
                    self.persist_config();
                } else {
                    self.status_message =
                        format!("Unknown theme '{name}'. Try: monochrome, catppuccin, tokyonight, gruvbox, helix");
                }
            }
            EditorEffect::Update { check_only, force } => {
                self.trigger_update(check_only, force);
            }
        }
    }

    fn trigger_lsp_action<F>(&mut self, f: F)
    where
        F: FnOnce(&velix_lsp::LspClient, &Path, usize, usize),
    {
        let (path, lang, version, text, line, utf16_col) = {
            let doc = self.active_doc();
            let Some(path) = doc.path.clone() else {
                self.status_message = "LSP requires a saved file on disk".into();
                return;
            };
            let slice = doc.text.slice(..);
            let pos = if self.vim.mode == Mode::Insert {
                doc.selection.primary().head.min(doc.text.len_chars())
            } else {
                doc.selection.primary().cursor(slice)
            };
            let line = if doc.text.len_chars() == 0 {
                0
            } else {
                doc.text.char_to_line(pos.min(doc.text.len_chars() - 1))
            };
            let char_col = pos.saturating_sub(doc.text.line_to_char(line));
            let utf16_col = if line < doc.text.len_lines() {
                char_col_to_utf16(slice.line(line), char_col)
            } else {
                0
            };
            (path, doc.language, doc.version, doc.text.to_string(), line, utf16_col)
        };

        if let Some(client) = self.lsp.ensure_client(lang, Some(&path)) {
            if !client.is_open(&path) {
                client.did_open(&path, lang.lsp_language_id_for_path(&path), version, &text);
            }
            if !client.initialized {
                self.status_message = format!("LSP: waiting for {}…", client.server_name);
            }
            f(client, &path, line, utf16_col);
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
            let line = d.start_line.min(doc.text.len_lines().saturating_sub(1));
            let ls = doc.text.line_to_char(line);
            let char_col = utf16_col_to_char(doc.text.slice(..).line(line), d.start_col);
            doc.selection = Selection::point(ls + char_col);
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
        let len = doc.text.len_chars();
        let pos = if matches!(self.vim.mode, Mode::Insert | Mode::Replace) {
            doc.selection.primary().head.min(len)
        } else {
            doc.selection.primary().cursor(doc.text.slice(..))
        };
        let line = if len == 0 {
            0
        } else {
            doc.text.char_to_line(pos)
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

    /// Notice files that other programs changed. Returns whether anything visible changed.
    pub fn poll_disk(&mut self) -> bool {
        let may_reload = self.vim.is_idle() && !self.macro_running();
        let mut visible = false;
        let ids: Vec<DocumentId> = self.documents.iter().map(|d| d.id).collect();
        for id in ids {
            let Some(doc) = self.doc_by_id_mut(id) else {
                continue;
            };
            let was_settled = doc.disk_settled();
            let status = doc.check_disk();
            if !doc.disk_settled() {
                continue;
            }
            let just_settled = !was_settled;
            if just_settled {
                self.unreadable.remove(&id);
            }
            let doc = self.doc_by_id(id).expect("doc exists");
            match status {
                DiskStatus::Changed if !doc.is_modified() => {
                    if may_reload && !self.unreadable.contains(&id) {
                        self.reload_doc(id);
                        visible = true;
                    }
                }
                DiskStatus::Changed if just_settled => {
                    self.status_message = conflict_message(doc);
                    visible = true;
                }
                DiskStatus::Deleted if just_settled => {
                    self.status_message = format!(
                        "{} was deleted on disk (:w writes it again)",
                        doc.display_name()
                    );
                    visible = true;
                }
                _ => {}
            }
        }
        visible
    }

    fn reload_doc(&mut self, id: DocumentId) {
        let Some(doc) = self.doc_by_id_mut(id) else {
            return;
        };
        let name = doc.display_name();
        let prev_version = doc.version;
        match doc.reload() {
            Ok(_) => {
                self.unreadable.remove(&id);
                self.status_message = format!("Reloaded {name}");
                if !self.macro_active {
                    self.sync_lsp_change(id, prev_version);
                }
                for pane in 0..self.panes.len() {
                    if self.panes[pane].doc_id == id {
                        self.ensure_cursor_visible(pane);
                    }
                }
            }
            Err(e) => {
                self.unreadable.insert(id);
                self.fail(format!("Cannot reload {name}: {e}"));
            }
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
                let norm = normalize_path(&path, &self.root_dir);
                for doc in &mut self.documents {
                    if let Some(dp) = &doc.path {
                        if dp == &norm || normalize_path(dp, &self.root_dir) == norm {
                            doc.diagnostics = diagnostics.clone();
                        }
                    }
                }
            }
            LspEvent::HoverResult { text } => {
                self.hover_popup = Some(text);
            }
            LspEvent::DefinitionResult { locations } => {
                if locations.len() == 1 {
                    let (path, line, col) = &locations[0];
                    self.open_in_active_pane(path, Some(*line), Some(*col));
                    let rel = path
                        .strip_prefix(&self.root_dir)
                        .unwrap_or(path)
                        .display()
                        .to_string();
                    self.status_message = format!("Definition: {rel}:{}:{}", line + 1, col + 1);
                } else if !locations.is_empty() {
                    self.open_locations_picker(locations);
                }
            }
            LspEvent::ReferencesResult { locations } => {
                if locations.is_empty() {
                    self.status_message = "LSP: no references found".into();
                } else {
                    self.open_locations_picker(locations);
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
                detail,
            } => {
                self.lsp
                    .mark_exited(language, &server_name, detail.as_deref());
                self.status_message = match detail {
                    Some(d) if !d.is_empty() => {
                        format!("LSP: {server_name} exited ({}): {d}", language.name())
                    }
                    _ => format!("LSP: {server_name} exited ({})", language.name()),
                };
            }
            LspEvent::Status(s) => {
                self.status_message = s;
            }
        }
    }

    fn open_locations_picker(&mut self, locations: Vec<(PathBuf, usize, usize)>) {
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

    pub fn mode(&self) -> Mode {
        self.vim.mode
    }
}

/// Resolve `path` relative to `root_dir`, canonicalizing existing paths (symlinks / `.` / `..`)
/// so buffer paths match URIs returned by language servers.
fn normalize_path(path: &Path, root_dir: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root_dir.join(path)
    };
    if let Ok(canon) = std::fs::canonicalize(&abs) {
        return canon;
    }
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Convert a 0-based Unicode char column on `line` to an LSP UTF-16 code-unit offset.
fn char_col_to_utf16(line: ropey::RopeSlice, char_col: usize) -> usize {
    let limit = char_col.min(line.len_chars());
    line.chars().take(limit).map(|c| c.len_utf16()).sum()
}

/// Convert an LSP UTF-16 code-unit offset on `line` back to a 0-based Unicode char column.
fn utf16_col_to_char(line: ropey::RopeSlice, utf16_col: usize) -> usize {
    let mut units = 0usize;
    let mut chars = 0usize;
    for c in line.chars() {
        if movement::is_line_break(c) {
            break;
        }
        let w = c.len_utf16();
        if units + w > utf16_col {
            break;
        }
        units += w;
        chars += 1;
    }
    chars
}

/// Like `App::doc_by_id_mut`, but leaves the rest of `App` free to borrow.
fn find_doc(documents: &mut [Document], id: DocumentId) -> &mut Document {
    documents
        .iter_mut()
        .find(|d| d.id == id)
        .expect("document must exist")
}

fn conflict_message(doc: &Document) -> String {
    format!(
        "{} changed on disk (:w! to overwrite, :e! to load it)",
        doc.display_name()
    )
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

        fn key(&mut self, c: char) {
            let code = match c {
                '\n' => CtKeyCode::Enter,
                '\x1b' => CtKeyCode::Esc,
                c => CtKeyCode::Char(c),
            };
            self.app
                .handle_crossterm_key(CtKeyEvent::new(code, KeyModifiers::NONE));
        }

        fn set_macro(&mut self, reg: char, text: &str) {
            let content = velix_vim::RegisterContent::single(text.into(), false);
            self.app.vim.registers.write(Some(reg), content, false);
        }

        /// Type keys, letting every macro they start run to its end.
        fn keys(&mut self, seq: &str) {
            for c in seq.chars() {
                self.key(c);
                while self.app.macro_running() {
                    self.app.step_macro();
                }
            }
        }

        fn write(&self, file: &str, content: &str) {
            fs::write(self.dir.join(file), content).unwrap();
        }

        /// Poll until a change on disk counts as settled.
        fn settle(&mut self) {
            self.app.poll_disk();
            self.app.poll_disk();
        }

        fn text(&self) -> String {
            self.app.active_doc().text.to_string()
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
    fn untouched_buffer_follows_the_disk_once_the_file_settles() {
        let mut f = Fixture::new("reload", &[("a.txt", "one\ntwo\n")]);
        f.keys("j");
        f.write("a.txt", "zero\none\ntwo\n");
        f.app.poll_disk();
        assert_eq!(f.text(), "one\ntwo\n", "may still be halfway through a write");
        assert!(f.app.poll_disk(), "a reload must redraw");
        assert_eq!(f.text(), "zero\none\ntwo\n");
        assert!(f.app.status_message.contains("Reloaded a.txt"), "{}", f.app.status_message);
        assert!(!f.app.poll_disk(), "nothing left to show");

        f.keys("x");
        assert_eq!(f.text(), "zero\none\nwo\n", "cursor stayed on its line");
        f.keys("uu");
        assert_eq!(f.text(), "one\ntwo\n");
    }

    #[test]
    fn background_buffers_are_reloaded_too() {
        let mut f = Fixture::new("reload-bg", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
        f.write("b.txt", "new b\n");
        f.settle();
        f.keys(":bn\n");
        assert_eq!(f.text(), "new b\n");
    }

    #[test]
    fn edited_buffer_is_kept_and_write_is_refused_until_forced() {
        let mut f = Fixture::new("conflict", &[("a.txt", "mine\n")]);
        f.keys("x");
        f.write("a.txt", "theirs, longer\n");
        f.settle();
        assert_eq!(f.text(), "ine\n");
        assert!(f.app.status_message.contains("changed on disk"), "{}", f.app.status_message);

        for cmd in [":w\n", ":wq\n"] {
            f.app.status_message.clear();
            f.keys(cmd);
            assert_eq!(f.read("a.txt"), "theirs, longer\n");
            assert!(!f.app.should_quit);
            assert!(f.app.status_message.contains(":w!"), "{}", f.app.status_message);
            assert!(f.app.status_message.contains(":e!"), "{}", f.app.status_message);
        }

        f.keys(":w!\n");
        assert_eq!(f.read("a.txt"), "ine\n");
        f.keys("x:w\n");
        assert_eq!(f.read("a.txt"), "ne\n", "back in sync, so no force needed");
    }

    #[test]
    fn write_notices_a_change_that_was_not_polled_yet() {
        let mut f = Fixture::new("conflict-fast", &[("a.txt", "mine\n")]);
        f.keys("x");
        f.write("a.txt", "theirs, longer\n");
        f.keys(":w\n");
        assert_eq!(f.read("a.txt"), "theirs, longer\n");
    }

    #[test]
    fn edit_bang_takes_the_disk_version_and_can_be_undone() {
        let mut f = Fixture::new("edit-bang", &[("a.txt", "mine\n")]);
        f.keys("x");
        f.write("a.txt", "theirs\n");

        f.keys(":e\n");
        assert_eq!(f.text(), "ine\n");
        assert!(f.app.status_message.contains(":e!"), "{}", f.app.status_message);

        f.keys(":e!\n");
        assert_eq!(f.text(), "theirs\n");
        assert!(!f.app.active_doc().is_modified());
        f.keys("u");
        assert_eq!(f.text(), "ine\n");
    }

    #[test]
    fn reload_waits_until_typing_is_over() {
        let mut f = Fixture::new("reload-insert", &[("a.txt", "old\n")]);
        f.write("a.txt", "new text\n");
        f.keys("i");
        f.settle();
        assert_eq!(f.text(), "old\n");
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Esc, KeyModifiers::NONE));
        f.settle();
        assert_eq!(f.text(), "new text\n");
    }

    #[test]
    fn unreadable_disk_content_keeps_the_buffer_and_is_reported_once() {
        let mut f = Fixture::new("reload-binary", &[("a.txt", "text\n")]);
        fs::write(f.dir.join("a.txt"), [0xff, 0xfe, 0x00]).unwrap();
        f.settle();
        assert_eq!(f.text(), "text\n");
        assert!(f.app.status_message.contains("a.txt"), "{}", f.app.status_message);
        f.app.status_message.clear();
        assert!(!f.app.poll_disk());
        assert_eq!(f.app.status_message, "");
    }

    #[test]
    fn terminal_paste_goes_to_the_buffer_or_the_open_picker() {
        let mut f = Fixture::new("paste", &[("a.txt", "x\n")]);
        f.app.handle_paste("dd\r");
        assert_eq!(f.text(), "dd\nx\n");
        f.keys(" f");
        f.app.handle_paste("a.tx\n");
        assert_eq!(f.app.picker.as_ref().unwrap().query, "a.tx");
        assert_eq!(f.text(), "dd\nx\n");
    }

    #[test]
    fn deleted_file_keeps_the_buffer_and_write_brings_it_back() {
        let mut f = Fixture::new("deleted", &[("a.txt", "text\n")]);
        fs::remove_file(f.dir.join("a.txt")).unwrap();
        f.settle();
        assert_eq!(f.text(), "text\n");
        assert!(f.app.status_message.contains("deleted"), "{}", f.app.status_message);
        f.keys(":w\n");
        assert_eq!(f.read("a.txt"), "text\n");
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

    const LINES: &str = "1\n2\n3\n4\n5\n6\n";

    #[test]
    fn macros_replay_with_counts_and_undo_as_one_step() {
        let mut f = Fixture::new("macro", &[("a.txt", LINES)]);
        f.keys("qaA;\x1bjq");
        f.keys("3@a");
        assert_eq!(f.text(), "1;\n2;\n3;\n4;\n5\n6\n");
        f.keys("u");
        assert_eq!(f.text(), "1;\n2\n3\n4\n5\n6\n");
        f.keys("jj@@");
        assert_eq!(f.text().matches(';').count(), 2);
        f.keys("x");
        f.keys("u");
        assert_eq!(f.text().matches(';').count(), 2, "later edits are separate steps");
    }

    #[test]
    fn a_macro_stops_at_the_end_of_the_file() {
        let mut f = Fixture::new("macro-end", &[("a.txt", LINES)]);
        f.keys("qaA;\x1bjq100@a");
        assert_eq!(f.text(), "1;\n2;\n3;\n4;\n5;\n6;\n");
    }

    #[test]
    fn a_macro_can_call_itself() {
        let mut f = Fixture::new("macro-rec", &[("a.txt", LINES)]);
        f.keys("qaqqaA;\x1bj@aq@a");
        assert_eq!(f.text(), "1;\n2;\n3;\n4;\n5;\n6;\n");
    }

    #[test]
    fn a_macro_continues_after_a_nested_one() {
        let mut f = Fixture::new("macro-nest", &[("a.txt", "abcdef\n")]);
        f.set_macro('b', "x");
        f.set_macro('a', "2@blx");
        f.keys("@a");
        assert_eq!(f.text(), "cef\n");
    }

    #[test]
    fn a_macro_can_edit_several_buffers() {
        let mut f = Fixture::new("macro-bn", &[("a.txt", "aaa\n"), ("b.txt", "bbb\n")]);
        f.set_macro('a', "x:bn<CR>");
        f.keys("3@a");
        assert_eq!(f.text(), "bb\n");
        f.keys(":bn\n");
        assert_eq!(f.text(), "a\n");
    }

    #[test]
    fn a_file_opened_by_a_macro_is_undone_with_it() {
        let mut f = Fixture::new("macro-open", &[("a.txt", "aaa\n")]);
        f.write("new.txt", "bbb\n");
        f.set_macro('a', ":e new.txt<CR>xx");
        f.keys("@a");
        assert_eq!(f.text(), "b\n");
        let (id, version) = *f.app.macro_synced.last().unwrap();
        assert_eq!((id, version), (f.app.active_doc_id(), f.app.active_doc().version));
        f.keys("u");
        assert_eq!(f.text(), "bbb\n");
    }

    #[test]
    fn a_refused_command_stops_the_macro() {
        let mut f = Fixture::new("macro-refused", &[("a.txt", "mine\n")]);
        f.keys("x");
        f.write("a.txt", "theirs, longer\n");
        f.set_macro('a', ":w<CR>dd");
        f.keys("@a");
        assert_eq!(f.text(), "ine\n");
        assert_eq!(f.read("a.txt"), "theirs, longer\n");
    }

    #[test]
    fn a_macro_stops_at_a_picker_instead_of_typing_into_the_buffer() {
        let mut f = Fixture::new("macro-picker", &[("a.txt", "abc\n")]);
        f.set_macro('a', " fdd");
        f.keys("@a");
        assert!(f.app.picker.is_some());
        assert_eq!(f.text(), "abc\n");
        f.keys("\x1bx");
        assert_eq!(f.text(), "bc\n");
    }

    #[test]
    fn an_endless_macro_can_be_interrupted_and_undone() {
        let mut f = Fixture::new("macro-endless", &[("a.txt", "abc\n")]);
        f.set_macro('a', "ix<Esc>@a");
        f.key('@');
        f.key('a');
        assert!(f.app.macro_running());
        f.app.step_macro();
        assert!(f.app.macro_running());
        f.app
            .handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(!f.app.macro_running());
        assert_eq!(f.app.mode(), Mode::Normal);
        assert_ne!(f.text(), "abc\n");
        f.keys("u");
        assert_eq!(f.text(), "abc\n");
    }

    #[test]
    fn keys_typed_during_a_macro_wait_for_it() {
        let mut f = Fixture::new("macro-typeahead", &[("a.txt", "abc\n")]);
        f.set_macro('a', "ix<Esc>");
        for c in "20000@a".chars() {
            f.key(c);
        }
        assert!(f.app.macro_running(), "needs to outlast one slice");
        f.keys("dd");
        assert_eq!(f.text(), "");
    }

    #[test]
    fn an_accepted_completion_is_recorded_as_its_result() {
        let mut f = Fixture::new("macro-completion", &[("a.txt", "a.Prin\nb.Prin\nc.Prin\n")]);
        f.keys("qaA");
        f.app.completion_popup = Some(CompletionPopup {
            items: vec![CompletionCandidate {
                label: "Println".into(),
                detail: None,
                insert_text: "Println".into(),
            }],
            selected: 0,
        });
        f.keys("\n\x1bqj@aj.");
        assert_eq!(f.text(), "a.Println\nb.Println\nc.Println\n");
    }

    #[test]
    fn options_and_theme_persist_across_restarts_via_config_toml() {
        let mut f = Fixture::new("config-persist", &[("a.txt", "hello\n")]);
        let cfg_path = f.dir.join("config/velix/config.toml");
        assert!(!cfg_path.exists());
        f.app.load_config(cfg_path.clone());
        assert!(cfg_path.exists());
        assert!(f.app.vim.registers.unnamed_clipboard);
        assert_eq!(f.app.theme.name, "monochrome");

        f.keys(":set clipboard=\n:theme tokyonight\n:set nonumber\n:set tabstop=2\n:set scrolloff=8\n");
        assert!(!f.app.vim.registers.unnamed_clipboard);
        assert_eq!(f.app.theme.name, "tokyonight");
        assert!(!f.app.options.number);
        assert_eq!(f.app.vim.tabstop, 2);
        assert_eq!(f.app.options.scrolloff, 8);
        assert!(cfg_path.exists());

        // Simulate restarting Velix with a fresh App loading the saved config.toml
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut restarted = App::new(f.dir.clone(), &[f.dir.join("a.txt")], tx).unwrap();
        restarted.load_config(cfg_path);
        assert!(!restarted.vim.registers.unnamed_clipboard);
        assert_eq!(restarted.theme.name, "tokyonight");
        assert!(!restarted.options.number);
        assert_eq!(restarted.vim.tabstop, 2);
        assert_eq!(restarted.options.scrolloff, 8);
    }

    #[test]
    fn lsp_definition_jumps_with_utf16_columns_and_opens_picker_for_multiple() {
        let mut f = Fixture::new(
            "lsp-def-jump",
            &[("a.txt", "let s = \"🚀한글\"; fn target() {}\n")],
        );
        let file = normalize_path(&f.dir.join("a.txt"), &f.dir);
        let line_slice = f.app.active_doc().text.slice(..).line(0);
        // "let s = \"🚀한글\"; fn " -> '🚀' is 2 UTF-16 code units, 1 char.
        let target_char = "let s = \"🚀한글\"; fn ".chars().count();
        let target_utf16 = char_col_to_utf16(line_slice, target_char);
        assert_eq!(target_utf16, target_char + 1);
        assert_eq!(utf16_col_to_char(line_slice, target_utf16), target_char);

        // Single definition jumps directly to the exact char column of `target`
        f.app.handle_lsp_event(LspEvent::DefinitionResult {
            locations: vec![(file.clone(), 0, target_utf16)],
        });
        assert_eq!(
            f.app.active_doc().selection.primary().head,
            target_char
        );
        assert!(f.app.picker.is_none());

        // Multiple definitions open the picker
        f.app.handle_lsp_event(LspEvent::DefinitionResult {
            locations: vec![(file.clone(), 0, 0), (file, 0, target_utf16)],
        });
        assert!(f.app.picker.is_some());
        assert_eq!(f.app.picker.as_ref().unwrap().all_items.len(), 2);
    }

    #[test]
    fn lsp_config_overrides_apply_before_opening_files_and_survive_theme_save() {
        let dir = std::env::temp_dir().join(format!(
            "velix-lsp-cfg-startup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let py_file = dir.join("main.py");
        std::fs::write(&py_file, "x = 1\n").unwrap();
        let cfg_path = dir.join("config.toml");
        std::fs::write(
            &cfg_path,
            "[lsp.python]\nenabled = false\n\n[lsp.java]\ncommand = \"jdtls\"\n\n[lsp.zig]\ncommand = \"zls\"\n",
        )
        .unwrap();

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new_with_config(
            dir.clone(),
            &[py_file],
            tx,
            Some(cfg_path.clone()),
        )
        .unwrap();

        // Opening main.py immediately saw [lsp.python] enabled = false
        assert!(app
            .lsp
            .detailed_info(velix_core::LanguageId::Python)
            .contains("disabled in config"));

        // Saving via :theme must preserve all [lsp.*] entries in config.toml
        for ch in ":theme gruvbox".chars() {
            app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));

        let reloaded = Config::load(&cfg_path).unwrap();
        assert_eq!(reloaded.theme, "gruvbox");
        assert!(!reloaded.lsp["python"].enabled);
        assert_eq!(reloaded.lsp["java"].command.as_deref(), Some("jdtls"));
        assert_eq!(reloaded.lsp["zig"].command.as_deref(), Some("zls"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explorer_opens_on_directory_cli_and_supports_tree_crud_and_splits() {
        let dir = std::env::temp_dir().join(format!(
            "velix-explorer-app-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("alpha.txt"), "hello alpha\n").unwrap();
        std::fs::write(dir.join("sub/beta.txt"), "hello beta\n").unwrap();

        // Launching with a directory opens and focuses the explorer at that directory
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(dir.clone(), &[dir.clone()], tx).unwrap();
        assert!(app.explorer_open);
        assert!(app.explorer_focused);

        // Entries: ["sub", "alpha.txt"]
        assert_eq!(app.explorer.as_ref().unwrap().entries[0].name, "sub");
        assert_eq!(app.explorer.as_ref().unwrap().entries[1].name, "alpha.txt");

        // Expand `sub` with `l`, move down to `beta.txt`, open with Enter
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('l'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('j'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.explorer_focused);
        assert!(app.explorer_open);
        assert_eq!(app.active_doc().text.to_string(), "hello beta\n");

        // Return focus to explorer with `<C-w>h`
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('w'), KeyModifiers::CONTROL));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('h'), KeyModifiers::NONE));
        assert!(app.explorer_focused);

        // Rename `beta.txt` -> `gamma.txt` and verify open buffer path updates
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('r'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('u'), KeyModifiers::CONTROL));
        for ch in "gamma.txt".chars() {
            app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));
        assert!(dir.join("sub/gamma.txt").exists());
        assert!(!dir.join("sub/beta.txt").exists());
        assert!(app
            .active_doc()
            .path
            .as_ref()
            .unwrap()
            .ends_with("sub/gamma.txt"));

        // Create a new file `notes.txt` in `sub/` via `a`
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('a'), KeyModifiers::NONE));
        for ch in "notes.txt".chars() {
            app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));
        assert!(dir.join("sub/notes.txt").exists());
        assert!(!app.explorer_focused);
        assert!(app
            .active_doc()
            .path
            .as_ref()
            .unwrap()
            .ends_with("sub/notes.txt"));

        // Focus explorer via `<Space>E`, delete `notes.txt` with `d` + `y` + Enter
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(' '), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('E'), KeyModifiers::NONE));
        assert!(app.explorer_focused);
        assert_eq!(
            app.explorer.as_ref().unwrap().selected_entry().unwrap().name,
            "notes.txt"
        );
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('d'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('y'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));
        assert!(!dir.join("sub/notes.txt").exists());

        // Open `alpha.txt` in a vertical split via `v`
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('G'), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('v'), KeyModifiers::NONE));
        assert_eq!(app.panes.len(), 2);
        assert!(!app.explorer_focused);
        assert_eq!(app.active_doc().text.to_string(), "hello alpha\n");

        // Toggle explorer closed with `<Space>e`
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(' '), KeyModifiers::NONE));
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('e'), KeyModifiers::NONE));
        assert!(!app.explorer_open);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explorer_position_config_set_and_right_side_focus_navigation() {
        let dir = std::env::temp_dir().join(format!(
            "velix-explorer-pos-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "hello\n").unwrap();
        let cfg_path = dir.join("config.toml");

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new_with_config(
            dir.clone(),
            &[file.clone()],
            tx,
            Some(cfg_path.clone()),
        )
        .unwrap();
        assert_eq!(app.options.explorer_position, ExplorerPosition::Left);

        // Change position via :set and verify persistence
        for ch in ":set explorer_position=right".chars() {
            app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.options.explorer_position, ExplorerPosition::Right);

        // Restarting loads [explorer] position = "right"
        let (tx2, _rx2) = mpsc::unbounded_channel();
        let mut restarted = App::new_with_config(
            dir.clone(),
            &[file],
            tx2,
            Some(cfg_path),
        )
        .unwrap();
        assert_eq!(restarted.options.explorer_position, ExplorerPosition::Right);

        // Open explorer (<Space>e) -> focused; <C-w>h returns to editor; <C-w>l focuses right explorer
        restarted.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(' '), KeyModifiers::NONE));
        restarted.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('e'), KeyModifiers::NONE));
        assert!(restarted.explorer_open && restarted.explorer_focused);

        restarted.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('w'), KeyModifiers::CONTROL));
        restarted.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('h'), KeyModifiers::NONE));
        assert!(!restarted.explorer_focused);

        restarted.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('w'), KeyModifiers::CONTROL));
        restarted.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('l'), KeyModifiers::NONE));
        assert!(restarted.explorer_focused);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wall_wqall_and_qall_handle_multiple_buffers_and_splits() {
        let mut f = Fixture::new("wqall", &[("a.txt", "aaa\n"), ("b.txt", "bbb\n")]);

        // Edit both buffers, `:wa` saves both without quitting
        f.keys("x:bn\nx:wa\n");
        assert_eq!(f.read("a.txt"), "aa\n");
        assert_eq!(f.read("b.txt"), "bb\n");
        assert!(!f.app.should_quit);

        // Open a vertical split, edit both buffers again, `:wqall` saves both and exits
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('w'), KeyModifiers::CONTROL));
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('v'), KeyModifiers::NONE));
        assert_eq!(f.app.panes.len(), 2);
        f.keys("x:bn\nx:wqall\n");
        assert_eq!(f.read("a.txt"), "a\n");
        assert_eq!(f.read("b.txt"), "b\n");
        assert!(f.app.should_quit);
    }

    #[test]
    fn wqall_refuses_disk_conflict_until_forced_and_refuses_unnamed_buffer() {
        let mut f = Fixture::new("wqall-conflict", &[("a.txt", "aaa\n"), ("b.txt", "bbb\n")]);
        f.keys("x:bn\nx");
        // Externally modify a.txt on disk
        fs::write(f.dir.join("a.txt"), "external\n").unwrap();

        f.keys(":wqall\n");
        assert!(!f.app.should_quit, "conflict on a.txt must block :wqall");
        assert_eq!(f.read("a.txt"), "external\n");
        assert_eq!(f.read("b.txt"), "bb\n");

        // `:wqall!` overwrites disk conflict and exits
        f.keys(":wqall!\n");
        assert!(f.app.should_quit);
        assert_eq!(f.read("a.txt"), "aa\n");

        // Modified unnamed scratch buffer cannot be written by `:wqa`
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut scratch = App::new(f.dir.clone(), &[], tx).unwrap();
        for ch in "ihello".chars() {
            scratch.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(ch), KeyModifiers::NONE));
        }
        scratch.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Esc, KeyModifiers::NONE));
        for ch in ":wqa".chars() {
            scratch.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char(ch), KeyModifiers::NONE));
        }
        scratch.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Enter, KeyModifiers::NONE));
        assert!(!scratch.should_quit);
        assert!(scratch.status_message.contains("No file name"));
    }

    #[test]
    fn quit_closes_split_while_qall_exits_entire_editor() {
        let mut f = Fixture::new("qall-splits", &[("a.txt", "aaa\n"), ("b.txt", "bbb\n")]);
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('w'), KeyModifiers::CONTROL));
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('v'), KeyModifiers::NONE));
        assert_eq!(f.app.panes.len(), 2);

        // `:q` closes just the split, keeping the editor open
        f.keys(":q\n");
        assert_eq!(f.app.panes.len(), 1);
        assert!(!f.app.should_quit);

        // Split again and modify a buffer: `:qa` refuses, `:qa!` exits everything
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('w'), KeyModifiers::CONTROL));
        f.app.handle_crossterm_key(CtKeyEvent::new(CtKeyCode::Char('v'), KeyModifiers::NONE));
        f.keys("x:qa\n");
        assert!(!f.app.should_quit);
        assert_eq!(f.app.panes.len(), 2);

        f.keys(":qa!\n");
        assert!(f.app.should_quit);
    }

    #[test]
    fn update_events_and_config_options_work_without_network() {
        use crate::updater::{InstallMethod, InstallReport, SemVer};

        let mut f = Fixture::new("update-events", &[("a.txt", "hello\n")]);
        let cfg_path = f.dir.join("config.toml");
        f.app.load_config(cfg_path.clone());

        // Toggle update options via `:set` and verify persistence in config.toml
        f.keys(":set auto_install=true\n");
        assert!(f.app.update_config.auto_install);
        f.keys(":set noupdate_check\n");
        assert!(!f.app.update_config.check);
        let reloaded = Config::load(&cfg_path).unwrap();
        assert!(reloaded.update.auto_install);
        assert!(!reloaded.update.check);

        // Background check error/up-to-date must stay silent
        f.app.status_message = "Ready".into();
        f.app.handle_update_event(UpdateEvent::CheckFinished {
            manual: false,
            install_if_available: false,
            force: false,
            result: Err("offline".into()),
        });
        assert_eq!(f.app.status_message, "Ready");

        // Startup check finding a newer release notifies user when auto_install is false
        let release = ReleaseInfo {
            tag_name: "v0.1.0-alpha.99".into(),
            version: SemVer::parse("v0.1.0-alpha.99").unwrap(),
            prerelease: true,
            html_url: "https://github.com/minusmo/velix/releases/tag/v0.1.0-alpha.99".into(),
            assets: Vec::new(),
        };
        f.app.handle_update_event(UpdateEvent::CheckFinished {
            manual: false,
            install_if_available: false,
            force: false,
            result: Ok(CheckOutcome::UpdateAvailable {
                current: SemVer::parse("0.1.0-alpha.13").unwrap(),
                latest: release.clone(),
            }),
        });
        assert_eq!(f.app.available_update.as_ref().map(|r| r.tag_name.as_str()), Some("v0.1.0-alpha.99"));
        assert!(f.app.status_message.contains("Update available: v0.1.0-alpha.99"));
        assert!(f.app.status_message.contains(":update"));

        // Install completion clears pending state and asks to restart
        f.app.update_in_progress = true;
        f.app.handle_update_event(UpdateEvent::InstallFinished {
            target_tag: "v0.1.0-alpha.99".into(),
            automatic: false,
            result: Ok(InstallReport {
                tag: "v0.1.0-alpha.99".into(),
                method: InstallMethod::PrebuiltBinary {
                    target: "aarch64-apple-darwin".into(),
                    binary_path: PathBuf::from("/usr/local/bin/velix"),
                },
            }),
        });
        assert!(!f.app.update_in_progress);
        assert!(f.app.available_update.is_none());
        assert!(f.app.status_message.contains("Updated Velix to v0.1.0-alpha.99 (prebuilt binary)"));
        assert!(f.app.status_message.contains("restart"));
    }
}
