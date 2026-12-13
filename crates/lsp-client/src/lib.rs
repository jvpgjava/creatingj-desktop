use creatingj_syntax::LanguageId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use thiserror::Error;

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_DIAGNOSTICS_PER_FILE: usize = 200;

#[derive(Debug, Error)]
pub enum LspError {
    #[error("Erro de I/O na comunicação LSP: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro JSON-RPC: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Frame LSP inválido ou acima do limite seguro: {0}")]
    InvalidFrame(String),
    #[error("Timeout aguardando resposta LSP para '{0}'")]
    Timeout(String),
    #[error("Servidor LSP retornou erro ({code}): {message}")]
    RpcError { code: i64, message: String },
    #[error("Canal LSP encerrado.")]
    Disconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Information,
    Hint,
}

impl DiagnosticSeverity {
    pub fn from_lsp_code(code: u64) -> Self {
        match code {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Information,
            _ => Self::Hint,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warning => "WARN",
            Self::Information => "INFO",
            Self::Hint => "HINT",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub uri: String,
    pub line: usize,
    pub character: usize,
    pub severity: DiagnosticSeverity,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    pub detail: Option<String>,
    pub insert_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub uri: String,
    pub line: usize,
    pub character: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspServerSpec {
    pub program: String,
    pub args: Vec<String>,
    pub language_id: &'static str,
}

#[allow(clippy::too_many_lines)]
pub fn default_server_for_language(lang: LanguageId) -> Option<LspServerSpec> {
    match lang {
        LanguageId::Rust => Some(LspServerSpec {
            program: "rust-analyzer".to_owned(),
            args: Vec::new(),
            language_id: "rust",
        }),
        LanguageId::TypeScript | LanguageId::Tsx => Some(LspServerSpec {
            program: "typescript-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "typescript",
        }),
        LanguageId::JavaScript | LanguageId::Jsx => Some(LspServerSpec {
            program: "typescript-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "javascript",
        }),
        LanguageId::Python => Some(LspServerSpec {
            program: "pyright-langserver".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "python",
        }),
        LanguageId::Java => Some(LspServerSpec {
            program: "jdtls".to_owned(),
            args: Vec::new(),
            language_id: "java",
        }),
        LanguageId::Kotlin => Some(LspServerSpec {
            program: "kotlin-language-server".to_owned(),
            args: Vec::new(),
            language_id: "kotlin",
        }),
        LanguageId::Go => Some(LspServerSpec {
            program: "gopls".to_owned(),
            args: Vec::new(),
            language_id: "go",
        }),
        LanguageId::C | LanguageId::Cpp | LanguageId::ObjectiveC => Some(LspServerSpec {
            program: "clangd".to_owned(),
            args: Vec::new(),
            language_id: "cpp",
        }),
        LanguageId::CSharp => Some(LspServerSpec {
            program: "omnisharp".to_owned(),
            args: vec!["--languageserver".to_owned()],
            language_id: "csharp",
        }),
        LanguageId::Zig => Some(LspServerSpec {
            program: "zls".to_owned(),
            args: Vec::new(),
            language_id: "zig",
        }),
        LanguageId::Swift => Some(LspServerSpec {
            program: "sourcekit-lsp".to_owned(),
            args: Vec::new(),
            language_id: "swift",
        }),
        LanguageId::Dart => Some(LspServerSpec {
            program: "dart".to_owned(),
            args: vec!["language-server".to_owned(), "--protocol=lsp".to_owned()],
            language_id: "dart",
        }),
        LanguageId::Php => Some(LspServerSpec {
            program: "intelephense".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "php",
        }),
        LanguageId::Ruby => Some(LspServerSpec {
            program: "solargraph".to_owned(),
            args: vec!["stdio".to_owned()],
            language_id: "ruby",
        }),
        LanguageId::Elixir => Some(LspServerSpec {
            program: "elixir-ls".to_owned(),
            args: Vec::new(),
            language_id: "elixir",
        }),
        LanguageId::Lua => Some(LspServerSpec {
            program: "lua-language-server".to_owned(),
            args: Vec::new(),
            language_id: "lua",
        }),
        LanguageId::Vue => Some(LspServerSpec {
            program: "vue-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "vue",
        }),
        LanguageId::Svelte => Some(LspServerSpec {
            program: "svelteserver".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "svelte",
        }),
        LanguageId::Html => Some(LspServerSpec {
            program: "vscode-html-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "html",
        }),
        LanguageId::Css | LanguageId::Scss => Some(LspServerSpec {
            program: "vscode-css-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "css",
        }),
        LanguageId::Json => Some(LspServerSpec {
            program: "vscode-json-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "json",
        }),
        LanguageId::Yaml => Some(LspServerSpec {
            program: "yaml-language-server".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "yaml",
        }),
        LanguageId::Toml => Some(LspServerSpec {
            program: "taplo".to_owned(),
            args: vec!["lsp".to_owned(), "stdio".to_owned()],
            language_id: "toml",
        }),
        LanguageId::Shell => Some(LspServerSpec {
            program: "bash-language-server".to_owned(),
            args: vec!["start".to_owned()],
            language_id: "shellscript",
        }),
        LanguageId::Terraform => Some(LspServerSpec {
            program: "terraform-ls".to_owned(),
            args: vec!["serve".to_owned()],
            language_id: "terraform",
        }),
        LanguageId::Dockerfile => Some(LspServerSpec {
            program: "docker-langserver".to_owned(),
            args: vec!["--stdio".to_owned()],
            language_id: "dockerfile",
        }),
        LanguageId::Markdown => Some(LspServerSpec {
            program: "marksman".to_owned(),
            args: vec!["server".to_owned()],
            language_id: "markdown",
        }),
        LanguageId::Nix => Some(LspServerSpec {
            program: "nil".to_owned(),
            args: Vec::new(),
            language_id: "nix",
        }),
        _ => None,
    }
}

pub fn encode_frame(payload: &Value) -> Result<Vec<u8>, LspError> {
    let body = serde_json::to_vec(payload)?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(LspError::InvalidFrame(
            "Payload excede o tamanho máximo permitido".to_owned(),
        ));
    }
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut frame = Vec::with_capacity(header.len() + body.len());
    frame.extend_from_slice(header.as_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

pub fn read_frame<R: BufRead>(reader: &mut R) -> Result<Option<Value>, LspError> {
    let mut content_length: Option<usize> = None;
    let mut header_line = String::new();

    loop {
        header_line.clear();
        let read = reader.read_line(&mut header_line)?;
        if read == 0 {
            return Ok(None);
        }
        let trimmed = header_line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, val)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("Content-Length")
        {
            let parsed = val
                .trim()
                .parse::<usize>()
                .map_err(|_| LspError::InvalidFrame("Content-Length não numérico".to_owned()))?;
            if parsed > MAX_FRAME_BYTES {
                return Err(LspError::InvalidFrame(format!(
                    "Content-Length {parsed} excede limite de {MAX_FRAME_BYTES} bytes"
                )));
            }
            content_length = Some(parsed);
        }
    }

    let len = content_length
        .ok_or_else(|| LspError::InvalidFrame("Cabeçalho Content-Length ausente".to_owned()))?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let value: Value = serde_json::from_slice(&body)?;
    Ok(Some(value))
}

pub fn path_to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let stripped = raw.strip_prefix("//?/").unwrap_or(&raw);
    if stripped.starts_with('/') {
        format!("file://{stripped}")
    } else {
        format!("file:///{stripped}")
    }
}

pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    if let Some(win_path) = rest.strip_prefix('/')
        && win_path.len() >= 2
        && win_path.as_bytes()[1] == b':'
    {
        return Some(PathBuf::from(win_path));
    }
    Some(PathBuf::from(rest))
}

type PendingMap = Arc<Mutex<HashMap<u64, mpsc::Sender<Result<Value, LspError>>>>>;
type DiagnosticsMap = Arc<Mutex<HashMap<String, Vec<Diagnostic>>>>;

pub struct LspClient {
    writer: Mutex<Box<dyn Write + Send>>,
    pending: PendingMap,
    diagnostics: DiagnosticsMap,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    child: Mutex<Option<Child>>,
    reader_thread: Mutex<Option<JoinHandle<()>>>,
}

impl LspClient {
    pub fn spawn(spec: &LspServerSpec, workspace_root: &Path) -> Result<Self, LspError> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn()?;

        let stdin: ChildStdin = child.stdin.take().ok_or(LspError::Disconnected)?;
        let stdout = child.stdout.take().ok_or(LspError::Disconnected)?;

        let client = Self::from_transport(BufReader::new(stdout), Box::new(stdin));
        if let Ok(mut guard) = client.child.lock() {
            *guard = Some(child);
        }
        Ok(client)
    }

    pub fn from_transport<R>(mut reader: R, writer: Box<dyn Write + Send>) -> Self
    where
        R: BufRead + Send + 'static,
    {
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let diagnostics: DiagnosticsMap = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));

        let pending_bg = Arc::clone(&pending);
        let diags_bg = Arc::clone(&diagnostics);
        let alive_bg = Arc::clone(&alive);

        let handle = thread::spawn(move || {
            while let Ok(Some(msg)) = read_frame(&mut reader) {
                dispatch_incoming(&msg, &pending_bg, &diags_bg);
            }
            alive_bg.store(false, Ordering::SeqCst);
            if let Ok(mut map) = pending_bg.lock() {
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err(LspError::Disconnected));
                }
            }
        });

        Self {
            writer: Mutex::new(writer),
            pending,
            diagnostics,
            next_id: AtomicU64::new(1),
            alive,
            child: Mutex::new(None),
            reader_thread: Mutex::new(Some(handle)),
        }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn initialize(&self, workspace_root: &Path, timeout: Duration) -> Result<Value, LspError> {
        let root_uri = path_to_file_uri(workspace_root);
        let res = self.request(
            "initialize",
            &json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": {
                        "hover": { "contentFormat": ["plaintext", "markdown"] },
                        "completion": { "completionItem": { "snippetSupport": false } },
                        "publishDiagnostics": {}
                    }
                }
            }),
            timeout,
        )?;
        self.notify("initialized", &json!({}))?;
        Ok(res)
    }

    pub fn did_open(
        &self,
        path: &Path,
        language_id: &str,
        version: i64,
        text: &str,
    ) -> Result<(), LspError> {
        self.notify(
            "textDocument/didOpen",
            &json!({
                "textDocument": {
                    "uri": path_to_file_uri(path),
                    "languageId": language_id,
                    "version": version,
                    "text": text
                }
            }),
        )
    }

    pub fn did_change(&self, path: &Path, version: i64, full_text: &str) -> Result<(), LspError> {
        self.notify(
            "textDocument/didChange",
            &json!({
                "textDocument": {
                    "uri": path_to_file_uri(path),
                    "version": version
                },
                "contentChanges": [{ "text": full_text }]
            }),
        )
    }

    pub fn hover(
        &self,
        path: &Path,
        line: usize,
        character: usize,
        timeout: Duration,
    ) -> Result<Option<String>, LspError> {
        let res = self.request(
            "textDocument/hover",
            &json!({
                "textDocument": { "uri": path_to_file_uri(path) },
                "position": { "line": line, "character": character }
            }),
            timeout,
        )?;
        Ok(extract_hover_text(&res))
    }

    pub fn completion(
        &self,
        path: &Path,
        line: usize,
        character: usize,
        timeout: Duration,
    ) -> Result<Vec<CompletionItem>, LspError> {
        let res = self.request(
            "textDocument/completion",
            &json!({
                "textDocument": { "uri": path_to_file_uri(path) },
                "position": { "line": line, "character": character }
            }),
            timeout,
        )?;
        Ok(extract_completions(&res))
    }

    pub fn goto_definition(
        &self,
        path: &Path,
        line: usize,
        character: usize,
        timeout: Duration,
    ) -> Result<Option<Location>, LspError> {
        let res = self.request(
            "textDocument/definition",
            &json!({
                "textDocument": { "uri": path_to_file_uri(path) },
                "position": { "line": line, "character": character }
            }),
            timeout,
        )?;
        Ok(extract_definition(&res))
    }

    pub fn all_diagnostics(&self) -> Vec<Diagnostic> {
        let Ok(map) = self.diagnostics.lock() else {
            return Vec::new();
        };
        let mut all = Vec::new();
        for items in map.values() {
            all.extend(items.iter().cloned());
        }
        all
    }

    pub fn request(
        &self,
        method: &str,
        params: &Value,
        timeout: Duration,
    ) -> Result<Value, LspError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut map = self.pending.lock().map_err(|_| LspError::Disconnected)?;
            map.insert(id, tx);
        }

        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        if let Err(err) = self.write_json(&payload) {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            return Err(err);
        }

        match rx.recv_timeout(timeout) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                let _ = self.notify("$/cancelRequest", &json!({ "id": id }));
                Err(LspError::Timeout(method.to_owned()))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(LspError::Disconnected),
        }
    }

    pub fn notify(&self, method: &str, params: &Value) -> Result<(), LspError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        self.write_json(&payload)
    }

    pub fn shutdown(&self) {
        if self.alive.swap(false, Ordering::SeqCst) {
            let _ = self.request("shutdown", &Value::Null, Duration::from_millis(400));
            let _ = self.notify("exit", &Value::Null);
        }
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Ok(mut guard) = self.reader_thread.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }

    fn write_json(&self, value: &Value) -> Result<(), LspError> {
        let frame = encode_frame(value)?;
        let mut writer = self.writer.lock().map_err(|_| LspError::Disconnected)?;
        writer.write_all(&frame)?;
        writer.flush()?;
        Ok(())
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn dispatch_incoming(msg: &Value, pending: &PendingMap, diagnostics: &DiagnosticsMap) {
    if let Some(id) = msg.get("id").and_then(Value::as_u64) {
        let tx = pending.lock().ok().and_then(|mut map| map.remove(&id));
        if let Some(tx) = tx {
            if let Some(err) = msg.get("error") {
                let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32000);
                let message = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Erro LSP")
                    .to_owned();
                let _ = tx.send(Err(LspError::RpcError { code, message }));
            } else {
                let result = msg.get("result").cloned().unwrap_or(Value::Null);
                let _ = tx.send(Ok(result));
            }
        }
        return;
    }

    if msg.get("method").and_then(Value::as_str) == Some("textDocument/publishDiagnostics")
        && let Some(params) = msg.get("params")
        && let Some(uri) = params.get("uri").and_then(Value::as_str)
    {
        let parsed = parse_diagnostics(uri, params.get("diagnostics"));
        if let Ok(mut map) = diagnostics.lock() {
            if parsed.is_empty() {
                map.remove(uri);
            } else {
                map.insert(uri.to_owned(), parsed);
            }
        }
    }
}

fn parse_diagnostics(uri: &str, raw: Option<&Value>) -> Vec<Diagnostic> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .take(MAX_DIAGNOSTICS_PER_FILE)
        .filter_map(|item| {
            let start = item.get("range")?.get("start")?;
            let line = usize::try_from(start.get("line")?.as_u64()?).ok()?;
            let character = usize::try_from(start.get("character")?.as_u64()?).ok()?;
            let severity = item
                .get("severity")
                .and_then(Value::as_u64)
                .map_or(DiagnosticSeverity::Error, DiagnosticSeverity::from_lsp_code);
            let message = item.get("message")?.as_str()?.to_owned();
            Some(Diagnostic {
                uri: uri.to_owned(),
                line,
                character,
                severity,
                message,
            })
        })
        .collect()
}

fn extract_hover_text(value: &Value) -> Option<String> {
    let contents = value.get("contents")?;
    if let Some(s) = contents.as_str() {
        return Some(s.to_owned());
    }
    if let Some(v) = contents.get("value").and_then(Value::as_str) {
        return Some(v.to_owned());
    }
    None
}

fn extract_completions(value: &Value) -> Vec<CompletionItem> {
    let list = value
        .as_array()
        .or_else(|| value.get("items").and_then(Value::as_array));
    let Some(items) = list else {
        return Vec::new();
    };
    items
        .iter()
        .take(50)
        .filter_map(|item| {
            let label = item.get("label")?.as_str()?.to_owned();
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let insert_text = item
                .get("insertText")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(CompletionItem {
                label,
                detail,
                insert_text,
            })
        })
        .collect()
}

fn extract_definition(value: &Value) -> Option<Location> {
    let target = if let Some(arr) = value.as_array() {
        arr.first()?
    } else {
        value
    };
    let uri = target
        .get("uri")
        .or_else(|| target.get("targetUri"))
        .and_then(Value::as_str)?
        .to_owned();
    let range = target
        .get("range")
        .or_else(|| target.get("targetSelectionRange"))?;
    let start = range.get("start")?;
    let line = usize::try_from(start.get("line")?.as_u64()?).ok()?;
    let character = usize::try_from(start.get("character")?.as_u64()?).ok()?;
    Some(Location {
        uri,
        line,
        character,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    struct ChannelWriter(mpsc::Sender<Vec<u8>>);
    impl Write for ChannelWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .send(buf.to_vec())
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "closed"))?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct ChannelReader {
        rx: mpsc::Receiver<Vec<u8>>,
        buf: Vec<u8>,
        pos: usize,
    }
    impl Read for ChannelReader {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            while self.pos >= self.buf.len() {
                let Ok(chunk) = self.rx.recv() else {
                    return Ok(0);
                };
                self.buf = chunk;
                self.pos = 0;
            }
            let n = (self.buf.len() - self.pos).min(out.len());
            out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    #[test]
    fn encodes_and_decodes_utf8_content_length_frames_and_rejects_oversized() {
        let payload = json!({"jsonrpc": "2.0", "id": 1, "method": "ação"});
        let framed = encode_frame(&payload).expect("encode ok");
        let mut cursor = Cursor::new(framed);
        let decoded = read_frame(&mut cursor)
            .expect("decode ok")
            .expect("frame present");
        assert_eq!(decoded, payload);

        let oversized = b"Content-Length: 999999999\r\n\r\n{}".to_vec();
        let mut bad_cursor = Cursor::new(oversized);
        assert!(read_frame(&mut bad_cursor).is_err());
    }

    #[test]
    fn handles_diagnostics_hover_completion_and_definition_over_jsonrpc() {
        let (c2s_tx, c2s_rx) = mpsc::channel::<Vec<u8>>();
        let (s2c_tx, s2c_rx) = mpsc::channel::<Vec<u8>>();

        let server_thread = thread::spawn(move || {
            let mut reader = BufReader::new(ChannelReader {
                rx: c2s_rx,
                buf: Vec::new(),
                pos: 0,
            });
            while let Ok(Some(req)) = read_frame(&mut reader) {
                let id = req.get("id").cloned();
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                match method {
                    "initialize" => {
                        let resp =
                            json!({"jsonrpc": "2.0", "id": id, "result": {"capabilities": {}}});
                        let _ = s2c_tx.send(encode_frame(&resp).expect("enc"));
                    }
                    "textDocument/didOpen" => {
                        let uri = req["params"]["textDocument"]["uri"].as_str().unwrap_or("");
                        let notif = json!({
                            "jsonrpc": "2.0",
                            "method": "textDocument/publishDiagnostics",
                            "params": {
                                "uri": uri,
                                "diagnostics": [{
                                    "range": {"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 8}},
                                    "severity": 1,
                                    "message": "variável não encontrada"
                                }]
                            }
                        });
                        let _ = s2c_tx.send(encode_frame(&notif).expect("enc"));
                    }
                    "textDocument/hover" => {
                        let resp = json!({"jsonrpc": "2.0", "id": id, "result": {"contents": {"kind": "markdown", "value": "fn main()"}}});
                        let _ = s2c_tx.send(encode_frame(&resp).expect("enc"));
                    }
                    "textDocument/completion" => {
                        let resp = json!({"jsonrpc": "2.0", "id": id, "result": {"items": [{"label": "println!", "detail": "macro"}]}});
                        let _ = s2c_tx.send(encode_frame(&resp).expect("enc"));
                    }
                    "textDocument/definition" => {
                        let resp = json!({"jsonrpc": "2.0", "id": id, "result": {"uri": "file:///src/main.rs", "range": {"start": {"line": 10, "character": 0}, "end": {"line": 10, "character": 4}}}});
                        let _ = s2c_tx.send(encode_frame(&resp).expect("enc"));
                    }
                    "shutdown" => {
                        let resp = json!({"jsonrpc": "2.0", "id": id, "result": null});
                        let _ = s2c_tx.send(encode_frame(&resp).expect("enc"));
                    }
                    "exit" => break,
                    _ => {}
                }
            }
        });

        let client = LspClient::from_transport(
            BufReader::new(ChannelReader {
                rx: s2c_rx,
                buf: Vec::new(),
                pos: 0,
            }),
            Box::new(ChannelWriter(c2s_tx)),
        );

        let root = Path::new("D:/workspace");
        let file = Path::new("D:/workspace/src/main.rs");
        let timeout = Duration::from_secs(3);

        assert!(client.initialize(root, timeout).is_ok());
        assert!(client.did_open(file, "rust", 1, "fn main() {}").is_ok());

        let hover = client.hover(file, 0, 3, timeout).expect("hover ok");
        assert_eq!(hover.as_deref(), Some("fn main()"));

        let comps = client
            .completion(file, 0, 3, timeout)
            .expect("completion ok");
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].label, "println!");

        let def = client.goto_definition(file, 0, 3, timeout).expect("def ok");
        assert_eq!(def.as_ref().map(|d| d.line), Some(10));

        let diags = client.all_diagnostics();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].line, 3);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Error);

        client.shutdown();
        let _ = server_thread.join();
    }
}
