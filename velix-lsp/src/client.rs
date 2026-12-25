use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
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
        locations: Vec<(PathBuf, usize, usize)>,
    },
    ReferencesResult {
        locations: Vec<(PathBuf, usize, usize)>,
    },
    CompletionResult {
        items: Vec<CompletionCandidate>,
    },
    /// The server process closed its output; it will not answer any more requests.
    Exited {
        language: LanguageId,
        server_name: String,
        detail: Option<String>,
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

impl PendingKind {
    fn label(self) -> &'static str {
        match self {
            Self::Initialize => "initialize",
            Self::Hover => "hover",
            Self::Definition => "definition",
            Self::References => "references",
            Self::Completion => "completion",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ServerSpec {
    pub command: &'static str,
    pub args: &'static [&'static str],
}

/// Per-language LSP override loaded from `[lsp.<lang>]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspServerOverride {
    pub enabled: bool,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
}

impl Default for LspServerOverride {
    fn default() -> Self {
        Self {
            enabled: true,
            command: None,
            args: None,
        }
    }
}

pub fn default_servers(lang: LanguageId) -> &'static [ServerSpec] {
    match lang {
        LanguageId::Rust => &[ServerSpec {
            command: "rust-analyzer",
            args: &[],
        }],
        LanguageId::Python => &[
            ServerSpec {
                command: "ty",
                args: &["server"],
            },
            ServerSpec {
                command: "pyrefly",
                args: &["lsp"],
            },
            ServerSpec {
                command: "basedpyright-langserver",
                args: &["--stdio"],
            },
            ServerSpec {
                command: "pyright-langserver",
                args: &["--stdio"],
            },
            ServerSpec {
                command: "pylsp",
                args: &[],
            },
        ],
        LanguageId::JavaScript => &[
            ServerSpec {
                command: "typescript-language-server",
                args: &["--stdio"],
            },
            ServerSpec {
                command: "vtsls",
                args: &["--stdio"],
            },
        ],
        LanguageId::Go => &[ServerSpec {
            command: "gopls",
            args: &[],
        }],
        LanguageId::C => &[ServerSpec {
            command: "clangd",
            args: &[],
        }],
        LanguageId::Java => &[ServerSpec {
            command: "jdtls",
            args: &[],
        }],
        LanguageId::Zig => &[ServerSpec {
            command: "zls",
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

/// Resolve a configured `command` and optional `args` into the actual executable
/// command string and argument list.
///
/// When `args` is `None`, known server presets automatically receive their
/// standard LSP subcommand/flags (e.g. `ty` -> `["server"]`, `pyrefly` -> `["lsp"]`,
/// `pyright` -> `pyright-langserver --stdio`, `jdtls` / `zls` -> `[]`).
/// When `args` is `Some(...)`, the user's `command` and `args` are used verbatim.
pub fn resolve_override_spec(command: &str, args: Option<&[String]>) -> (String, Vec<String>) {
    let trimmed = command.trim();
    if let Some(explicit_args) = args {
        return (trimmed.to_string(), explicit_args.to_vec());
    }

    // Friendly shorthand names when no path separator is used.
    if !trimmed.contains('/') && !trimmed.contains('\\') {
        match trimmed {
            "basedpyright" => {
                return (
                    "basedpyright-langserver".to_string(),
                    vec!["--stdio".to_string()],
                );
            }
            "pyright" => {
                return (
                    "pyright-langserver".to_string(),
                    vec!["--stdio".to_string()],
                );
            }
            _ => {}
        }
    }

    let base = command_display_name(trimmed);
    let preset_args: &[&str] = match base.as_str() {
        "ty" => &["server"],
        "pyrefly" => &["lsp"],
        "basedpyright-langserver"
        | "pyright-langserver"
        | "typescript-language-server"
        | "vtsls"
        | "vscode-json-language-server" => &["--stdio"],
        "taplo" => &["lsp", "stdio"],
        _ => &[],
    };
    (
        trimmed.to_string(),
        preset_args.iter().map(|s| (*s).to_string()).collect(),
    )
}

fn command_display_name(command: &str) -> String {
    let name = Path::new(command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(command);
    name.strip_suffix(".exe").unwrap_or(name).to_string()
}

fn root_markers(lang: LanguageId) -> &'static [&'static str] {
    match lang {
        LanguageId::Rust => &["Cargo.toml"],
        LanguageId::Go => &["go.work", "go.mod"],
        LanguageId::JavaScript => &["tsconfig.json", "jsconfig.json", "package.json"],
        LanguageId::Python => &[
            "pyproject.toml",
            "ty.toml",
            "pyrefly.toml",
            "pyrightconfig.json",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
        ],
        LanguageId::C => &["compile_commands.json", ".clangd", "CMakeLists.txt", "Makefile"],
        LanguageId::Java => &[
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            "mvnw",
            "gradlew",
            ".project",
        ],
        LanguageId::Zig => &["build.zig", "build.zig.zon", "zls.json"],
        LanguageId::Json | LanguageId::Toml | LanguageId::PlainText => &[],
    }
}

/// Find the best project root for `file_path` by walking upward from its parent directory
/// looking for language-specific markers, falling back to `.git`, then `fallback_root`.
pub fn detect_project_root(lang: LanguageId, file_path: Option<&Path>, fallback_root: &Path) -> PathBuf {
    let start_dir = file_path
        .and_then(|p| if p.is_dir() { Some(p) } else { p.parent() })
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(fallback_root);

    let markers = root_markers(lang);
    // For Rust workspaces, prefer the outermost Cargo.toml within the git repo so
    // workspace crates resolve cross-crate definitions cleanly.
    if lang == LanguageId::Rust {
        let mut outermost_cargo: Option<PathBuf> = None;
        for dir in start_dir.ancestors() {
            if dir.join("Cargo.toml").is_file() {
                outermost_cargo = Some(dir.to_path_buf());
            }
            if dir.join(".git").exists() {
                if let Some(root) = outermost_cargo {
                    return root;
                }
                return dir.to_path_buf();
            }
        }
        if let Some(root) = outermost_cargo {
            return root;
        }
    } else if !markers.is_empty() {
        for dir in start_dir.ancestors() {
            if markers.iter().any(|m| dir.join(m).exists()) {
                return dir.to_path_buf();
            }
        }
    }

    for dir in start_dir.ancestors() {
        if dir.join(".git").exists() {
            return dir.to_path_buf();
        }
    }

    fallback_root.to_path_buf()
}

fn expand_tilde(cmd: &str) -> PathBuf {
    if let Some(rest) = cmd.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(cmd)
}

fn resolve_command_path(cmd: &str) -> Option<PathBuf> {
    let expanded = expand_tilde(cmd);
    if cmd.contains('/') || cmd.contains('\\') || expanded.is_absolute() {
        return is_executable(&expanded).then_some(expanded);
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(cmd);
            if is_executable(&full) {
                return Some(full);
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub fn path_to_uri(path: &Path) -> Result<String> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let normalized = std::fs::canonicalize(&abs).unwrap_or(abs);
    Url::from_file_path(&normalized)
        .map(|u| u.to_string())
        .map_err(|_| anyhow!("failed to convert path to file URI: {}", normalized.display()))
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let path = Url::parse(uri).ok()?.to_file_path().ok()?;
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

const INITIALIZE_ID: i64 = 1;

fn initialize_request(root_dir: &Path) -> Value {
    let root_uri = path_to_uri(root_dir).unwrap_or_else(|_| "file:///".to_string());
    let root_name = root_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workspace".to_string());
    json!({
        "jsonrpc": "2.0",
        "id": INITIALIZE_ID,
        "method": "initialize",
        "params": {
            "processId": std::process::id(),
            "clientInfo": {
                "name": "velix",
                "version": env!("CARGO_PKG_VERSION")
            },
            "rootUri": root_uri,
            "workspaceFolders": [{
                "uri": root_uri,
                "name": root_name
            }],
            "capabilities": {
                "workspace": {
                    "workspaceFolders": true,
                    "configuration": true
                },
                "window": {
                    "workDoneProgress": true
                },
                "textDocument": {
                    "synchronization": {
                        "dynamicRegistration": false,
                        "didSave": true
                    },
                    "hover": {
                        "dynamicRegistration": false,
                        "contentFormat": ["markdown", "plaintext"]
                    },
                    "definition": {
                        "dynamicRegistration": false,
                        "linkSupport": true
                    },
                    "references": {
                        "dynamicRegistration": false
                    },
                    "completion": {
                        "dynamicRegistration": false,
                        "completionItem": {
                            "snippetSupport": false
                        }
                    },
                    "publishDiagnostics": {
                        "relatedInformation": true
                    }
                }
            }
        }
    })
}

/// Build the JSON-RPC response for a server-to-client request so servers never stall waiting on us.
fn server_request_response(id: &Value, method: &str, params: Option<&Value>, root_dir: &Path) -> Value {
    match method {
        "workspace/configuration" => {
            let count = params
                .and_then(|p| p.get("items"))
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": vec![Value::Null; count]
            })
        }
        "workspace/workspaceFolders" => {
            let root_uri = path_to_uri(root_dir).unwrap_or_else(|_| "file:///".to_string());
            let root_name = root_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "workspace".to_string());
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [{ "uri": root_uri, "name": root_name }]
            })
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create"
        | "workspace/semanticTokens/refresh"
        | "workspace/inlayHint/refresh"
        | "workspace/codeLens/refresh"
        | "workspace/diagnostic/refresh" => {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": Value::Null
            })
        }
        _ => {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("Method not found: {method}")
                }
            })
        }
    }
}

pub struct LspClient {
    pub language: LanguageId,
    pub server_name: String,
    pub root_dir: PathBuf,
    outbound_tx: mpsc::UnboundedSender<Value>,
    pending: Arc<Mutex<HashMap<i64, PendingKind>>>,
    opened_docs: Mutex<HashSet<PathBuf>>,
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
        let args: Vec<String> = spec.args.iter().map(|a| (*a).to_string()).collect();
        let display_name = command_display_name(spec.command);
        Self::spawn_command(
            language,
            Path::new(spec.command),
            &display_name,
            &args,
            root_dir,
            event_tx,
        )
    }

    pub fn spawn_command(
        language: LanguageId,
        executable: &Path,
        display_name: &str,
        args: &[String],
        root_dir: &Path,
        event_tx: mpsc::UnboundedSender<LspEvent>,
    ) -> Result<Self> {
        tokio::runtime::Handle::try_current()
            .map_err(|_| anyhow!("LSP requires an active Tokio runtime"))?;
        let canonical_root = std::fs::canonicalize(root_dir).unwrap_or_else(|_| root_dir.to_path_buf());
        let mut child = Command::new(executable)
            .args(args)
            .current_dir(&canonical_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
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
        let stderr = child.stderr.take();

        // Capture the tail of stderr so startup/crash errors are surfaced clearly.
        let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(stderr) = stderr {
            let tail = Arc::clone(&stderr_tail);
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut line = String::new();
                while let Ok(n) = reader.read_line(&mut line).await {
                    if n == 0 {
                        break;
                    }
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        if let Ok(mut guard) = tail.lock() {
                            if guard.len() >= 8 {
                                guard.pop_front();
                            }
                            guard.push_back(trimmed.to_string());
                        }
                    }
                    line.clear();
                }
            });
        }

        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<Value>();
        let (server_reply_tx, mut server_reply_rx) = mpsc::unbounded_channel::<Value>();
        let (ready_tx, ready_rx) = oneshot::channel::<()>();
        let pending: Arc<Mutex<HashMap<i64, PendingKind>>> = Arc::new(Mutex::new(HashMap::from([
            (INITIALIZE_ID, PendingKind::Initialize),
        ])));

        // Writer task. The protocol forbids sending client requests/notifications before
        // `initialized`, while server-to-client responses (if any arrive during handshake)
        // are written immediately via `server_reply_rx`.
        let init_req = initialize_request(&canonical_root);
        tokio::spawn(async move {
            let handshake = async {
                write_message(&mut stdin, &init_req).await?;
                let mut ready_rx = ready_rx;
                loop {
                    tokio::select! {
                        res = &mut ready_rx => {
                            res?;
                            break;
                        }
                        Some(reply) = server_reply_rx.recv() => {
                            write_message(&mut stdin, &reply).await?;
                        }
                    }
                }
                let initialized = json!({
                    "jsonrpc": "2.0",
                    "method": "initialized",
                    "params": {}
                });
                write_message(&mut stdin, &initialized).await
            };
            if handshake.await.is_ok() {
                loop {
                    tokio::select! {
                        biased;
                        Some(reply) = server_reply_rx.recv() => {
                            if write_message(&mut stdin, &reply).await.is_err() {
                                break;
                            }
                        }
                        msg = outbound_rx.recv() => {
                            let Some(msg) = msg else { break; };
                            if write_message(&mut stdin, &msg).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            let _ = child.kill().await;
        });

        // Reader task
        let pending_reader = Arc::clone(&pending);
        let server_name = display_name.to_string();
        let server_name_task = server_name.clone();
        let root_for_reader = canonical_root.clone();
        tokio::spawn(async move {
            let mut ready_tx = Some(ready_tx);
            let mut reader = BufReader::new(stdout);
            let mut init_error: Option<String> = None;
            loop {
                let msg = match read_message(&mut reader).await {
                    Ok(Some(msg)) => msg,
                    Ok(None) => break,
                    Err(e) => {
                        init_error = Some(format!("protocol error: {e}"));
                        break;
                    }
                };

                // 1. Server-to-client REQUEST (has both `id` and `method`) — MUST reply!
                if let (Some(id), Some(method)) = (msg.get("id"), msg.get("method").and_then(|v| v.as_str())) {
                    let reply = server_request_response(id, method, msg.get("params"), &root_for_reader);
                    let _ = server_reply_tx.send(reply);
                    continue;
                }

                // 2. Response to one of our client requests (has `id`, no `method`)
                if let Some(id) = msg.get("id").and_then(|v| v.as_i64()) {
                    let kind = pending_reader.lock().ok().and_then(|mut g| g.remove(&id));
                    match kind {
                        Some(PendingKind::Initialize) => {
                            if let Some(err) = extract_error_message(&msg) {
                                init_error = Some(err);
                                break;
                            }
                            if let Some(ready) = ready_tx.take() {
                                let _ = ready.send(());
                            }
                            let _ = event_tx.send(LspEvent::Initialized {
                                language,
                                server_name: server_name_task.clone(),
                            });
                        }
                        Some(kind) => handle_response(kind, &msg, &event_tx),
                        None => {}
                    }
                    continue;
                }

                // 3. Server-to-client notification (no `id`, has `method`)
                if let Some(method) = msg.get("method").and_then(|v| v.as_str()) {
                    if method == "textDocument/publishDiagnostics" {
                        if let Some((path, diagnostics)) = parse_diagnostics(msg.get("params")) {
                            let _ = event_tx.send(LspEvent::Diagnostics { path, diagnostics });
                        }
                    }
                }
            }

            // Give the stderr reader a brief moment to collect any final error line on crash.
            tokio::task::yield_now().await;
            let detail = init_error.or_else(|| {
                stderr_tail
                    .lock()
                    .ok()
                    .and_then(|g| g.back().cloned())
            });
            let _ = event_tx.send(LspEvent::Exited {
                language,
                server_name: server_name_task,
                detail,
            });
        });

        Ok(Self {
            language,
            server_name,
            root_dir: canonical_root,
            outbound_tx,
            pending,
            opened_docs: Mutex::new(HashSet::new()),
            next_id: AtomicI64::new(INITIALIZE_ID + 1),
            initialized: false,
        })
    }

    pub fn notify(&self, method: &str, params: Value) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let _ = self.outbound_tx.send(msg);
    }

    /// Synchronously register the pending request and enqueue it in strict FIFO order
    /// behind any preceding `didOpen` / `didChange` notifications.
    fn request(&self, method: &str, params: Value, kind: PendingKind) {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.pending.lock() {
            guard.insert(id, kind);
        }
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let _ = self.outbound_tx.send(msg);
    }

    pub fn did_open(&self, path: &Path, language_id: &str, version: i32, text: &str) {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Ok(mut opened) = self.opened_docs.lock() {
            if !opened.insert(canonical.clone()) {
                return;
            }
        }
        if let Ok(uri) = path_to_uri(&canonical) {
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

    pub fn is_open(&self, path: &Path) -> bool {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.opened_docs
            .lock()
            .map(|g| g.contains(&canonical))
            .unwrap_or(false)
    }

    pub fn did_change(&self, path: &Path, version: i32, text: &str) {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.is_open(&canonical) {
            return;
        }
        if let Ok(uri) = path_to_uri(&canonical) {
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
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Ok(uri) = path_to_uri(&canonical) {
            self.notify(
                "textDocument/didSave",
                json!({
                    "textDocument": { "uri": uri },
                    "text": text
                }),
            );
        }
    }

    pub fn did_close(&self, path: &Path) {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Ok(mut opened) = self.opened_docs.lock() {
            if !opened.remove(&canonical) {
                return;
            }
        }
        if let Ok(uri) = path_to_uri(&canonical) {
            self.notify(
                "textDocument/didClose",
                json!({
                    "textDocument": { "uri": uri }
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

fn extract_error_message(msg: &Value) -> Option<String> {
    let err = msg.get("error")?;
    let message = err
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown error");
    if let Some(code) = err.get("code").and_then(|v| v.as_i64()) {
        Some(format!("{message} (code {code})"))
    } else {
        Some(message.to_string())
    }
}

fn handle_response(
    kind: PendingKind,
    msg: &Value,
    event_tx: &mpsc::UnboundedSender<LspEvent>,
) {
    if let Some(err) = extract_error_message(msg) {
        let _ = event_tx.send(LspEvent::Status(format!("LSP {} error: {err}", kind.label())));
        return;
    }

    let result = msg.get("result");
    match kind {
        // Consumed by the reader task, which completes the handshake.
        PendingKind::Initialize => {}
        PendingKind::Hover => {
            if let Some(text) = parse_hover(result) {
                let _ = event_tx.send(LspEvent::HoverResult { text });
            } else {
                let _ = event_tx.send(LspEvent::Status("LSP: no hover info".into()));
            }
        }
        PendingKind::Definition => {
            let locs = parse_locations(result);
            if !locs.is_empty() {
                let _ = event_tx.send(LspEvent::DefinitionResult { locations: locs });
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
        return (!s.trim().is_empty()).then(|| s.to_string());
    }
    if let Some(val) = contents.get("value").and_then(|v| v.as_str()) {
        return (!val.trim().is_empty()).then(|| val.to_string());
    }
    if let Some(arr) = contents.as_array() {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .map(ToString::to_string)
                    .or_else(|| item.get("value").and_then(|v| v.as_str()).map(ToString::to_string))
            })
            .filter(|s| !s.trim().is_empty())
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
                .get("textEdit")
                .and_then(|v| v.get("newText"))
                .or_else(|| item.get("insertText"))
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

/// Manages language servers per `LanguageId` in the current workspace, with
/// zero-config auto-detection and optional `[lsp.<lang>]` overrides from `config.toml`.
pub struct LspManager {
    root_dir: PathBuf,
    event_tx: mpsc::UnboundedSender<LspEvent>,
    clients: HashMap<LanguageId, LspClient>,
    unavailable: HashMap<LanguageId, String>,
    overrides: HashMap<LanguageId, LspServerOverride>,
}

impl LspManager {
    pub fn new(root_dir: PathBuf, event_tx: mpsc::UnboundedSender<LspEvent>) -> Self {
        Self {
            root_dir,
            event_tx,
            clients: HashMap::new(),
            unavailable: HashMap::new(),
            overrides: HashMap::new(),
        }
    }

    /// Replace per-language server overrides (from `[lsp.<lang>]` in `config.toml`).
    pub fn set_overrides(&mut self, overrides: HashMap<LanguageId, LspServerOverride>) {
        self.overrides = overrides;
        self.unavailable.clear();
    }

    pub fn ensure_client(&mut self, language: LanguageId, file_path: Option<&Path>) -> Option<&LspClient> {
        if self.clients.contains_key(&language) {
            return self.clients.get(&language);
        }
        if self.unavailable.contains_key(&language) {
            return None;
        }

        let project_root = detect_project_root(language, file_path, &self.root_dir);

        if let Some(ov) = self.overrides.get(&language).cloned() {
            if !ov.enabled {
                self.unavailable
                    .insert(language, "disabled in config".to_string());
                return None;
            }
            if let Some(cmd) = ov
                .command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let (resolved_cmd, args) = resolve_override_spec(cmd, ov.args.as_deref());
                let Some(exe_path) = resolve_command_path(&resolved_cmd) else {
                    self.unavailable.insert(
                        language,
                        format!("{resolved_cmd} not found (configured in config.toml)"),
                    );
                    return None;
                };
                let display_name = command_display_name(&resolved_cmd);
                match LspClient::spawn_command(
                    language,
                    &exe_path,
                    &display_name,
                    &args,
                    &project_root,
                    self.event_tx.clone(),
                ) {
                    Ok(client) => {
                        self.clients.insert(language, client);
                        return self.clients.get(&language);
                    }
                    Err(e) => {
                        self.unavailable
                            .insert(language, format!("{display_name} failed: {e}"));
                        return None;
                    }
                }
            }
        }

        let specs = default_servers(language);
        for spec in specs {
            if let Some(exe_path) = resolve_command_path(spec.command) {
                let args: Vec<String> = spec.args.iter().map(|a| (*a).to_string()).collect();
                let display_name = command_display_name(spec.command);
                match LspClient::spawn_command(
                    language,
                    &exe_path,
                    &display_name,
                    &args,
                    &project_root,
                    self.event_tx.clone(),
                ) {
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
        if !specs.is_empty() {
            let reason = if specs.len() == 1 {
                format!("{} not installed", specs[0].command)
            } else {
                let names: Vec<&str> = specs.iter().map(|s| s.command).collect();
                format!("not installed (tried: {})", names.join(", "))
            };
            self.unavailable.insert(language, reason);
        }
        None
    }

    pub fn mark_initialized(&mut self, language: LanguageId) {
        if let Some(c) = self.clients.get_mut(&language) {
            c.initialized = true;
        }
    }

    /// Forget a server that died so requests report it instead of silently going nowhere.
    pub fn mark_exited(&mut self, language: LanguageId, server_name: &str, detail: Option<&str>) {
        self.clients.remove(&language);
        let msg = match detail {
            Some(d) if !d.is_empty() => format!("{server_name} exited: {d}"),
            _ => format!("{server_name} exited"),
        };
        self.unavailable.insert(language, msg);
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
                "LSP active for {}: {} (root={}, initialized={})",
                language.name(),
                c.server_name,
                c.root_dir.display(),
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
        assert!(path.ends_with("demo.rs"));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
        assert_eq!(diags[0].start_line, 3);
        assert_eq!(diags[0].message, "cannot find value `x`");
    }

    #[test]
    fn completion_prefers_the_servers_text_edit() {
        let result = json!([{
            "label": " printf(const char *, ...)",
            "insertText": "printf",
            "textEdit": {
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 3 }
                },
                "newText": "printf_edit"
            }
        }]);
        let items = parse_completions(Some(&result));
        assert_eq!(items[0].insert_text, "printf_edit");
    }

    #[test]
    fn resolves_builtin_presets_and_explicit_args_overrides() {
        assert_eq!(
            resolve_override_spec("ty", None),
            ("ty".to_string(), vec!["server".to_string()])
        );
        assert_eq!(
            resolve_override_spec("/opt/homebrew/bin/ty", None),
            ("/opt/homebrew/bin/ty".to_string(), vec!["server".to_string()])
        );
        assert_eq!(
            resolve_override_spec("pyrefly", None),
            ("pyrefly".to_string(), vec!["lsp".to_string()])
        );
        assert_eq!(
            resolve_override_spec("basedpyright", None),
            ("basedpyright-langserver".to_string(), vec!["--stdio".to_string()])
        );
        assert_eq!(
            resolve_override_spec("pyright", None),
            ("pyright-langserver".to_string(), vec!["--stdio".to_string()])
        );
        assert_eq!(
            resolve_override_spec("jdtls", None),
            ("jdtls".to_string(), Vec::<String>::new())
        );
        assert_eq!(
            resolve_override_spec("zls", None),
            ("zls".to_string(), Vec::<String>::new())
        );

        let custom_args = vec!["-data".to_string(), "/tmp/jdtls-ws".to_string()];
        assert_eq!(
            resolve_override_spec("jdtls", Some(&custom_args)),
            ("jdtls".to_string(), custom_args)
        );
    }

    #[test]
    fn lsp_manager_respects_disabled_and_missing_configured_override() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut mgr = LspManager::new(std::env::temp_dir(), tx);
        mgr.set_overrides(HashMap::from([
            (
                LanguageId::Python,
                LspServerOverride {
                    enabled: false,
                    command: Some("ty".to_string()),
                    args: None,
                },
            ),
            (
                LanguageId::Java,
                LspServerOverride {
                    enabled: true,
                    command: Some("/nonexistent/velix-custom-jdtls".to_string()),
                    args: None,
                },
            ),
        ]));

        assert!(mgr.ensure_client(LanguageId::Python, None).is_none());
        assert!(mgr
            .detailed_info(LanguageId::Python)
            .contains("disabled in config"));

        assert!(mgr.ensure_client(LanguageId::Java, None).is_none());
        assert!(mgr
            .detailed_info(LanguageId::Java)
            .contains("/nonexistent/velix-custom-jdtls not found"));
    }

    #[test]
    fn detects_workspace_root_for_nested_rust_go_python_java_and_zig_files() {
        let base = std::env::temp_dir().join(format!("velix-root-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let crate_src = base.join("ws/member/src");
        std::fs::create_dir_all(&crate_src).unwrap();
        std::fs::create_dir_all(base.join("ws/.git")).unwrap();
        std::fs::write(base.join("ws/Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(base.join("ws/member/Cargo.toml"), "[package]\n").unwrap();
        let rs_file = crate_src.join("lib.rs");
        std::fs::write(&rs_file, "").unwrap();

        let root = detect_project_root(LanguageId::Rust, Some(&rs_file), &base);
        assert_eq!(root, base.join("ws"));

        let go_pkg = base.join("goproj/cmd/app");
        std::fs::create_dir_all(&go_pkg).unwrap();
        std::fs::write(base.join("goproj/go.mod"), "module example\n").unwrap();
        let go_file = go_pkg.join("main.go");
        std::fs::write(&go_file, "").unwrap();

        let go_root = detect_project_root(LanguageId::Go, Some(&go_file), &base);
        assert_eq!(go_root, base.join("goproj"));

        let py_pkg = base.join("pyproj/src/pkg");
        std::fs::create_dir_all(&py_pkg).unwrap();
        std::fs::write(base.join("pyproj/pyrefly.toml"), "").unwrap();
        let py_file = py_pkg.join("app.py");
        std::fs::write(&py_file, "").unwrap();
        assert_eq!(
            detect_project_root(LanguageId::Python, Some(&py_file), &base),
            base.join("pyproj")
        );

        let java_pkg = base.join("javaproj/src/main/java/com/example");
        std::fs::create_dir_all(&java_pkg).unwrap();
        std::fs::write(base.join("javaproj/pom.xml"), "<project/>").unwrap();
        let java_file = java_pkg.join("Main.java");
        std::fs::write(&java_file, "").unwrap();
        assert_eq!(
            detect_project_root(LanguageId::Java, Some(&java_file), &base),
            base.join("javaproj")
        );

        let zig_pkg = base.join("zigproj/src");
        std::fs::create_dir_all(&zig_pkg).unwrap();
        std::fs::write(base.join("zigproj/build.zig"), "").unwrap();
        let zig_file = zig_pkg.join("main.zig");
        std::fs::write(&zig_file, "").unwrap();
        assert_eq!(
            detect_project_root(LanguageId::Zig, Some(&zig_file), &base),
            base.join("zigproj")
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    mod handshake {
        use super::*;
        use std::time::Duration;

        /// Run `script` as a language server; `$1` is a file where it logs what it receives.
        async fn received_by_server(name: &str, script: &'static str) -> String {
            let log = std::env::temp_dir().join(format!("velix-lsp-{}-{name}", std::process::id()));
            let log_arg: &'static str = Box::leak(log.display().to_string().into_boxed_str());
            let args: &'static [&'static str] = Box::leak(vec!["-c", script, "sh", log_arg].into());
            let spec = ServerSpec { command: "sh", args };

            let (tx, _rx) = mpsc::unbounded_channel();
            let client =
                LspClient::spawn(LanguageId::Rust, &spec, &std::env::temp_dir(), tx).unwrap();
            client.did_open(Path::new("/tmp/demo.rs"), "rust", 0, "fn main() {}");
            tokio::time::sleep(Duration::from_millis(500)).await;
            let received = std::fs::read_to_string(&log).unwrap();
            let _ = std::fs::remove_file(&log);
            received
        }

        #[tokio::test]
        async fn sends_nothing_but_initialize_until_the_server_responds() {
            let received = received_by_server("silent", "cat > \"$1\"").await;
            assert!(received.contains("\"initialize\""), "{received}");
            assert!(!received.contains("didOpen"), "{received}");
        }

        #[tokio::test]
        async fn sends_initialized_before_queued_notifications() {
            let received = received_by_server(
                "ready",
                r#"printf 'Content-Length: 36\r\n\r\n{"jsonrpc":"2.0","id":1,"result":{}}'; cat > "$1""#,
            )
            .await;
            let initialized = received.find("\"initialized\"").expect("initialized sent");
            let did_open = received.find("didOpen").expect("didOpen sent");
            assert!(initialized < did_open, "{received}");
        }

        #[tokio::test]
        async fn reports_when_the_server_exits_with_stderr() {
            let spec = ServerSpec {
                command: "sh",
                args: &["-c", "echo 'missing toolchain component' >&2; exit 1"],
            };
            let (tx, mut rx) = mpsc::unbounded_channel();
            let _client =
                LspClient::spawn(LanguageId::Rust, &spec, &std::env::temp_dir(), tx).unwrap();
            let event = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await;
            assert!(
                matches!(
                    event,
                    Ok(Some(LspEvent::Exited {
                        language: LanguageId::Rust,
                        detail: Some(ref d),
                        ..
                    })) if d.contains("missing toolchain component")
                ),
                "{event:?}"
            );
        }

        #[tokio::test]
        async fn answers_server_requests_and_returns_definition_locations() {
            // Mock LSP server written in python3:
            // 1. Reads initialize -> replies ok
            // 2. Sends server->client `workspace/configuration` and `client/registerCapability` requests
            // 3. Verifies the client replies to BOTH before answering `textDocument/definition`!
            let py = r#"
import sys, json

def read_msg():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        s = line.decode().strip()
        if not s:
            break
        k, v = s.split(":", 1)
        headers[k.strip().lower()] = v.strip()
    n = int(headers["content-length"])
    return json.loads(sys.stdin.buffer.read(n).decode())

def send_msg(obj):
    body = json.dumps(obj).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
    sys.stdout.buffer.flush()

init = read_msg()
assert init["method"] == "initialize"
assert "definition" in init["params"]["capabilities"]["textDocument"]
assert len(init["params"]["workspaceFolders"]) == 1
send_msg({"jsonrpc": "2.0", "id": init["id"], "result": {"capabilities": {"definitionProvider": True}}})

# Ask client for workspace/configuration and client/registerCapability
send_msg({
    "jsonrpc": "2.0",
    "id": "cfg-1",
    "method": "workspace/configuration",
    "params": {"items": [{"section": "rust-analyzer"}, {"section": "files"}]}
})
send_msg({
    "jsonrpc": "2.0",
    "id": 99,
    "method": "client/registerCapability",
    "params": {"registrations": []}
})

got_cfg = False
got_reg = False
pending_def = None

while True:
    m = read_msg()
    if m is None:
        break
    if m.get("id") == "cfg-1":
        assert m["result"] == [None, None], f"bad cfg reply: {m}"
        got_cfg = True
    elif m.get("id") == 99:
        assert m["result"] is None, f"bad reg reply: {m}"
        got_reg = True
    elif m.get("method") == "textDocument/definition":
        pending_def = m

    if pending_def and got_cfg and got_reg:
        send_msg({
            "jsonrpc": "2.0",
            "id": pending_def["id"],
            "result": [{
                "targetUri": pending_def["params"]["textDocument"]["uri"],
                "targetRange": {"start": {"line": 10, "character": 0}, "end": {"line": 12, "character": 1}},
                "targetSelectionRange": {"start": {"line": 10, "character": 3}, "end": {"line": 10, "character": 8}}
            }]
        })
        break
"#;
            let spec = ServerSpec {
                command: "python3",
                args: Box::leak(vec!["-u", "-c", py].into()),
            };
            let (tx, mut rx) = mpsc::unbounded_channel();
            let client =
                LspClient::spawn(LanguageId::Rust, &spec, &std::env::temp_dir(), tx).unwrap();
            let demo = std::env::temp_dir().join("velix-mock-def.rs");
            std::fs::write(&demo, "fn main() {}\n").unwrap();
            client.did_open(&demo, "rust", 0, "fn main() {}\n");
            client.request_definition(&demo, 0, 3);

            let mut got_init = false;
            let mut got_def = None;
            for _ in 0..5 {
                match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
                    Ok(Some(LspEvent::Initialized { .. })) => got_init = true,
                    Ok(Some(LspEvent::DefinitionResult { locations })) => {
                        got_def = Some(locations);
                        break;
                    }
                    Ok(Some(other)) => panic!("unexpected event: {other:?}"),
                    other => panic!("timeout or closed: {other:?}"),
                }
            }
            let _ = std::fs::remove_file(&demo);
            assert!(got_init);
            let locs = got_def.expect("definition locations");
            assert_eq!(locs.len(), 1);
            assert_eq!(locs[0].1, 10);
            assert_eq!(locs[0].2, 3);
        }
    }
}
