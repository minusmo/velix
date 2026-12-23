use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use tokio::io::BufReader;
use tokio::process::Command;
use tokio::sync::{mpsc, Mutex};
use url::Url;
use velix_core::{Diagnostic, DiagnosticSeverity, LanguageId};

use crate::transport::{read_message, write_message};

#[derive(Debug, Clone)]
pub struct CompletionCandidate {
    pub label: String,
    pub detail: Option<String>,
    pub insert_text: String,
}

#[derive(Debug, Clone)]
pub enum LspEvent {
    Initialized {
        language: LanguageId,
        server_name: String,
    },
    Diagnostics {
        path: PathBuf,
        diagnostics: Vec<Diagnostic>,
    },
    HoverResult {
        text: String,
    },
    DefinitionResult {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    ReferencesResult {
        locations: Vec<(PathBuf, usize, usize)>,
    },
    CompletionResult {
        items: Vec<CompletionCandidate>,
    },
    Status(String),
}

#[derive(Debug, Clone, Copy)]
enum PendingKind {
    Initialize,
    Hover,
    Definition,
    References,
    Completion,
}

#[derive(Debug, Clone)]
pub struct ServerSpec {
    pub command: &'static str,
    pub args: &'static [&'static str],
}

pub fn default_servers(lang: LanguageId) -> &'static [ServerSpec] {
    match lang {
        LanguageId::Rust => &[ServerSpec {
            command: "rust-analyzer",
            args: &[],
        }],
        LanguageId::Python => &[
            ServerSpec {
                command: "pyright-langserver",
                args: &["--stdio"],
            },
            ServerSpec {
                command: "pylsp",
                args: &[],
            },
        ],
        LanguageId::JavaScript => &[ServerSpec {
            command: "typescript-language-server",
            args: &["--stdio"],
        }],
        LanguageId::Go => &[ServerSpec {
            command: "gopls",
            args: &[],
        }],
        LanguageId::C => &[ServerSpec {
            command: "clangd",
            args: &[],
        }],
        LanguageId::Json => &[ServerSpec {
            command: "vscode-json-language-server",
            args: &["--stdio"],
        }],
        LanguageId::Toml => &[ServerSpec {
            command: "taplo",
            args: &["lsp", "stdio"],
        }],
        LanguageId::PlainText => &[],
    }
}

fn find_in_path(cmd: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(cmd);
            if full.is_file() {
                return true;
            }
        }
    }
    false
}

pub fn path_to_uri(path: &Path) -> Result<String> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Url::from_file_path(&abs)
        .map(|u| u.to_string())
        .map_err(|_| anyhow!("failed to convert path to file URI: {}", abs.display()))
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    Url::parse(uri).ok()?.to_file_path().ok()
}

pub struct LspClient {
    pub language: LanguageId,
    pub server_name: String,
    outbound_tx: mpsc::UnboundedSender<Value>,
    pending: Arc<Mutex<HashMap<i64, PendingKind>>>,
    next_id: AtomicI64,
    pub initialized: bool,
}

impl LspClient {
    pub fn spawn(
        language: LanguageId,
        spec: &ServerSpec,
        root_dir: &Path,
        event_tx: mpsc::UnboundedSender<LspEvent>,
    ) -> Result<Self> {
        let mut child = Command::new(spec.command)
            .args(spec.args)
            .current_dir(root_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("failed to open LSP stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("failed to open LSP stdout"))?;

        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<Value>();
        let pending: Arc<Mutex<HashMap<i64, PendingKind>>> = Arc::new(Mutex::new(HashMap::new()));

        // Writer task
        tokio::spawn(async move {
            while let Some(msg) = outbound_rx.recv().await {
                if write_message(&mut stdin, &msg).await.is_err() {
                    break;
                }
            }
            let _ = child.kill().await;
        });

        // Reader task
        let pending_reader = Arc::clone(&pending);
        let outbound_reader = outbound_tx.clone();
        let server_name = spec.command.to_string();
        let server_name_task = server_name.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(msg)) = read_message(&mut reader).await {
                // Response to our request
                if let Some(id) = msg.get("id").and_then(|v| v.as_i64()) {
                    if msg.get("method").is_none() {
                        let kind = pending_reader.lock().await.remove(&id);
                        if let Some(kind) = kind {
                            handle_response(
                                kind,
                                &msg,
                                language,
                                &server_name_task,
                                &outbound_reader,
                                &event_tx,
                            );
                        }
                        continue;
                    }
                }
                // Notification from server
                if let Some(method) = msg.get("method").and_then(|v| v.as_str()) {
                    if method == "textDocument/publishDiagnostics" {
                        if let Some((path, diagnostics)) = parse_diagnostics(msg.get("params")) {
                            let _ = event_tx.send(LspEvent::Diagnostics { path, diagnostics });
                        }
                    }
                }
            }
        });

        let client = Self {
            language,
            server_name,
            outbound_tx,
            pending,
            next_id: AtomicI64::new(1),
            initialized: false,
        };

        // Send initialize handshake immediately
        let root_uri = path_to_uri(root_dir).unwrap_or_else(|_| "file:///".to_string());
        let id = client.next_id.fetch_add(1, Ordering::SeqCst);
        let pending_init = Arc::clone(&client.pending);
        tokio::spawn(async move {
            pending_init.lock().await.insert(id, PendingKind::Initialize);
        });
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": {
                        "hover": { "contentFormat": ["markdown", "plaintext"] },
                        "completion": { "completionItem": { "snippetSupport": false } },
                        "publishDiagnostics": {}
                    }
                }
            }
        });
        let _ = client.outbound_tx.send(init_req);

        Ok(client)
    }

    pub fn notify(&self, method: &str, params: Value) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let _ = self.outbound_tx.send(msg);
    }

    fn request(&self, method: &str, params: Value, kind: PendingKind) {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let pending = Arc::clone(&self.pending);
        let outbound = self.outbound_tx.clone();
        let method = method.to_string();
        tokio::spawn(async move {
            pending.lock().await.insert(id, kind);
            let msg = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params
            });
            let _ = outbound.send(msg);
        });
    }

    pub fn did_open(&self, path: &Path, language_id: &str, version: i32, text: &str) {
        if let Ok(uri) = path_to_uri(path) {
            self.notify(
                "textDocument/didOpen",
                json!({
                    "textDocument": {
                        "uri": uri,
                        "languageId": language_id,
                        "version": version,
                        "text": text
                    }
                }),
            );
        }
    }

    pub fn did_change(&self, path: &Path, version: i32, text: &str) {
        if let Ok(uri) = path_to_uri(path) {
            self.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": { "uri": uri, "version": version },
                    "contentChanges": [{ "text": text }]
                }),
            );
        }
    }

    pub fn did_save(&self, path: &Path, text: &str) {
        if let Ok(uri) = path_to_uri(path) {
            self.notify(
                "textDocument/didSave",
                json!({
                    "textDocument": { "uri": uri },
                    "text": text
                }),
            );
        }
    }

    pub fn request_hover(&self, path: &Path, line: usize, character: usize) {
        if let Ok(uri) = path_to_uri(path) {
            self.request(
                "textDocument/hover",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line, "character": character }
                }),
                PendingKind::Hover,
            );
        }
    }

    pub fn request_definition(&self, path: &Path, line: usize, character: usize) {
        if let Ok(uri) = path_to_uri(path) {
            self.request(
                "textDocument/definition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line, "character": character }
                }),
                PendingKind::Definition,
            );
        }
    }

    pub fn request_references(&self, path: &Path, line: usize, character: usize) {
        if let Ok(uri) = path_to_uri(path) {
            self.request(
                "textDocument/references",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line, "character": character },
                    "context": { "includeDeclaration": true }
                }),
                PendingKind::References,
            );
        }
    }

    pub fn request_completion(&self, path: &Path, line: usize, character: usize) {
        if let Ok(uri) = path_to_uri(path) {
            self.request(
                "textDocument/completion",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line, "character": character }
                }),
                PendingKind::Completion,
            );
        }
    }
}

fn handle_response(
    kind: PendingKind,
    msg: &Value,
    language: LanguageId,
    server_name: &str,
    outbound: &mpsc::UnboundedSender<Value>,
    event_tx: &mpsc::UnboundedSender<LspEvent>,
) {
    let result = msg.get("result");
    match kind {
        PendingKind::Initialize => {
            let _ = outbound.send(json!({
                "jsonrpc": "2.0",
                "method": "initialized",
                "params": {}
            }));
            let _ = event_tx.send(LspEvent::Initialized {
                language,
                server_name: server_name.to_string(),
            });
        }
        PendingKind::Hover => {
            if let Some(text) = parse_hover(result) {
                let _ = event_tx.send(LspEvent::HoverResult { text });
            } else {
                let _ = event_tx.send(LspEvent::Status("LSP: no hover info".into()));
            }
        }
        PendingKind::Definition => {
            if let Some((path, line, col)) = parse_first_location(result) {
                let _ = event_tx.send(LspEvent::DefinitionResult { path, line, col });
            } else {
                let _ = event_tx.send(LspEvent::Status("LSP: definition not found".into()));
            }
        }
        PendingKind::References => {
            let locs = parse_locations(result);
            let _ = event_tx.send(LspEvent::ReferencesResult { locations: locs });
        }
        PendingKind::Completion => {
            let items = parse_completions(result);
            let _ = event_tx.send(LspEvent::CompletionResult { items });
        }
    }
}

pub fn parse_diagnostics(params: Option<&Value>) -> Option<(PathBuf, Vec<Diagnostic>)> {
    let params = params?;
    let uri = params.get("uri")?.as_str()?;
    let path = uri_to_path(uri)?;
    let arr = params.get("diagnostics")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let range = item.get("range")?;
        let start = range.get("start")?;
        let end = range.get("end")?;
        let severity = match item.get("severity").and_then(|v| v.as_u64()).unwrap_or(1) {
            1 => DiagnosticSeverity::Error,
            2 => DiagnosticSeverity::Warning,
            3 => DiagnosticSeverity::Info,
            _ => DiagnosticSeverity::Hint,
        };
        out.push(Diagnostic {
            start_line: start.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            start_col: start.get("character").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            end_line: end.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            end_col: end.get("character").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            severity,
            message: item
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            source: item
                .get("source")
                .and_then(|v| v.as_str())
                .map(ToString::to_string),
        });
    }
    Some((path, out))
}

fn parse_hover(result: Option<&Value>) -> Option<String> {
    let contents = result?.get("contents")?;
    if let Some(s) = contents.as_str() {
        return Some(s.to_string());
    }
    if let Some(val) = contents.get("value").and_then(|v| v.as_str()) {
        return Some(val.to_string());
    }
    if let Some(arr) = contents.as_array() {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .map(ToString::to_string)
                    .or_else(|| item.get("value").and_then(|v| v.as_str()).map(ToString::to_string))
            })
            .collect();
        if !parts.is_empty() {
            return Some(parts.join("\n\n"));
        }
    }
    None
}

fn parse_locations(result: Option<&Value>) -> Vec<(PathBuf, usize, usize)> {
    let Some(res) = result else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let extract = |obj: &Value| -> Option<(PathBuf, usize, usize)> {
        let uri = obj
            .get("uri")
            .or_else(|| obj.get("targetUri"))?
            .as_str()?;
        let range = obj
            .get("range")
            .or_else(|| obj.get("targetSelectionRange"))
            .or_else(|| obj.get("targetRange"))?;
        let start = range.get("start")?;
        let path = uri_to_path(uri)?;
        let line = start.get("line")?.as_u64()? as usize;
        let col = start.get("character")?.as_u64()? as usize;
        Some((path, line, col))
    };

    if let Some(arr) = res.as_array() {
        for item in arr {
            if let Some(loc) = extract(item) {
                out.push(loc);
            }
        }
    } else if let Some(loc) = extract(res) {
        out.push(loc);
    }
    out
}

fn parse_first_location(result: Option<&Value>) -> Option<(PathBuf, usize, usize)> {
    parse_locations(result).into_iter().next()
}

fn parse_completions(result: Option<&Value>) -> Vec<CompletionCandidate> {
    let Some(res) = result else {
        return Vec::new();
    };
    let arr = res
        .as_array()
        .or_else(|| res.get("items").and_then(|v| v.as_array()));
    let Some(arr) = arr else {
        return Vec::new();
    };
    arr.iter()
        .take(50)
        .filter_map(|item| {
            let label = item.get("label")?.as_str()?.to_string();
            let detail = item
                .get("detail")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let insert_text = item
                .get("insertText")
                .and_then(|v| v.as_str())
                .unwrap_or(&label)
                .to_string();
            Some(CompletionCandidate {
                label,
                detail,
                insert_text,
            })
        })
        .collect()
}

/// Manages zero-config language servers per `LanguageId` in the current workspace.
pub struct LspManager {
    root_dir: PathBuf,
    event_tx: mpsc::UnboundedSender<LspEvent>,
    clients: HashMap<LanguageId, LspClient>,
    unavailable: HashMap<LanguageId, String>,
}

impl LspManager {
    pub fn new(root_dir: PathBuf, event_tx: mpsc::UnboundedSender<LspEvent>) -> Self {
        Self {
            root_dir,
            event_tx,
            clients: HashMap::new(),
            unavailable: HashMap::new(),
        }
    }

    pub fn ensure_client(&mut self, language: LanguageId) -> Option<&LspClient> {
        if self.clients.contains_key(&language) {
            return self.clients.get(&language);
        }
        if self.unavailable.contains_key(&language) {
            return None;
        }
        let specs = default_servers(language);
        for spec in specs {
            if find_in_path(spec.command) {
                match LspClient::spawn(language, spec, &self.root_dir, self.event_tx.clone()) {
                    Ok(client) => {
                        self.clients.insert(language, client);
                        return self.clients.get(&language);
                    }
                    Err(e) => {
                        self.unavailable
                            .insert(language, format!("{} failed: {e}", spec.command));
                        return None;
                    }
                }
            }
        }
        if let Some(first) = specs.first() {
            self.unavailable
                .insert(language, format!("{} not installed", first.command));
        }
        None
    }

    pub fn mark_initialized(&mut self, language: LanguageId) {
        if let Some(c) = self.clients.get_mut(&language) {
            c.initialized = true;
        }
    }

    pub fn get(&self, language: LanguageId) -> Option<&LspClient> {
        self.clients.get(&language)
    }

    pub fn status_label(&self, language: LanguageId) -> String {
        if let Some(c) = self.clients.get(&language) {
            if c.initialized {
                format!("LSP:{}", c.server_name)
            } else {
                format!("LSP:{}…", c.server_name)
            }
        } else {
            "LSP:off".to_string()
        }
    }

    pub fn detailed_info(&self, language: LanguageId) -> String {
        if let Some(c) = self.clients.get(&language) {
            format!(
                "LSP active for {}: {} (initialized={})",
                language.name(),
                c.server_name,
                c.initialized
            )
        } else if let Some(reason) = self.unavailable.get(&language) {
            format!("LSP unavailable for {}: {}", language.name(), reason)
        } else {
            format!("No language server configured for {}", language.name())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_publish_diagnostics() {
        let params = json!({
            "uri": "file:///tmp/demo.rs",
            "diagnostics": [{
                "range": {
                    "start": { "line": 3, "character": 4 },
                    "end": { "line": 3, "character": 10 }
                },
                "severity": 1,
                "source": "rustc",
                "message": "cannot find value `x`"
            }]
        });
        let (path, diags) = parse_diagnostics(Some(&params)).unwrap();
        assert_eq!(path, PathBuf::from("/tmp/demo.rs"));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
        assert_eq!(diags[0].start_line, 3);
        assert_eq!(diags[0].message, "cannot find value `x`");
    }
}
