use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use thiserror::Error;

const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum HttpClientError {
    #[error("Erro de I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("URL inválida ou vazia: {0}")]
    InvalidUrl(String),
    #[error("Formato inválido na importação: {0}")]
    InvalidImport(String),
    #[error("Erro de rede/HTTP: {0}")]
    Network(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub const ALL: [Self; 7] = [
        Self::Get,
        Self::Post,
        Self::Put,
        Self::Patch,
        Self::Delete,
        Self::Head,
        Self::Options,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }

    pub fn bru_block_name(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Post => "post",
            Self::Put => "put",
            Self::Patch => "patch",
            Self::Delete => "delete",
            Self::Head => "head",
            Self::Options => "options",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "get" => Some(Self::Get),
            "post" => Some(Self::Post),
            "put" => Some(Self::Put),
            "patch" => Some(Self::Patch),
            "delete" => Some(Self::Delete),
            "head" => Some(Self::Head),
            "options" => Some(Self::Options),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BodyKind {
    #[default]
    None,
    Json,
    Text,
    FormUrlEncoded,
    Multipart,
    GraphQl,
}

impl BodyKind {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Json,
        Self::Text,
        Self::FormUrlEncoded,
        Self::Multipart,
        Self::GraphQl,
    ];

    pub fn bru_label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Json => "json",
            Self::Text => "text",
            Self::FormUrlEncoded => "formUrlEncoded",
            Self::Multipart => "multipartForm",
            Self::GraphQl => "graphql",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::None => "Nenhum",
            Self::Json => "JSON",
            Self::Text => "Texto",
            Self::FormUrlEncoded => "Form URL",
            Self::Multipart => "Multipart",
            Self::GraphQl => "GraphQL",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AuthConfig {
    #[default]
    None,
    Bearer {
        token: String,
    },
    Basic {
        username: String,
        password: String,
    },
    ApiKey {
        key: String,
        value: String,
        in_query: bool,
    },
}

impl AuthConfig {
    pub fn bru_label(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bearer { .. } => "bearer",
            Self::Basic { .. } => "basic",
            Self::ApiKey { .. } => "apikey",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValueItem {
    pub enabled: bool,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultipartField {
    pub enabled: bool,
    pub key: String,
    pub value: String,
    pub is_file: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BruAssertion {
    pub expr: String,
    pub expectation: String,
}

/// Post-response variable extractor (e.g. `token` <- `res.body.accessToken`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostResponseCapture {
    pub var_name: String,
    pub expr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiRequest {
    pub name: String,
    pub folder: String,
    pub seq: usize,
    pub method: HttpMethod,
    pub url: String,
    pub query_params: Vec<KeyValueItem>,
    pub headers: Vec<KeyValueItem>,
    pub body_kind: BodyKind,
    pub body_text: String,
    pub form_fields: Vec<KeyValueItem>,
    pub multipart_fields: Vec<MultipartField>,
    pub graphql_variables: String,
    pub auth: AuthConfig,
    pub vars: BTreeMap<String, String>,
    pub assertions: Vec<BruAssertion>,
    pub captures: Vec<PostResponseCapture>,
    pub file_path: Option<PathBuf>,
}

impl Default for ApiRequest {
    fn default() -> Self {
        Self {
            name: "Nova Requisição".to_owned(),
            folder: String::new(),
            seq: 1,
            method: HttpMethod::Get,
            url: "https://api-creatingj.jgnx.com.br/actuator/health".to_owned(),
            query_params: Vec::new(),
            headers: vec![KeyValueItem {
                enabled: true,
                key: "Accept".to_owned(),
                value: "application/json".to_owned(),
            }],
            body_kind: BodyKind::None,
            body_text: "{\n  \n}".to_owned(),
            form_fields: Vec::new(),
            multipart_fields: Vec::new(),
            graphql_variables: "{\n  \n}".to_owned(),
            auth: AuthConfig::None,
            vars: BTreeMap::new(),
            assertions: vec![BruAssertion {
                expr: "res.status".to_owned(),
                expectation: "eq 200".to_owned(),
            }],
            captures: Vec::new(),
            file_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ApiEnvironment {
    pub name: String,
    pub vars: BTreeMap<String, String>,
    pub secret_keys: Vec<String>,
    pub file_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssertionResult {
    pub expr: String,
    pub expectation: String,
    pub actual: String,
    pub passed: bool,
}

#[derive(Debug, Clone)]
pub struct HttpExecutionResponse {
    pub status: u16,
    pub status_text: String,
    pub elapsed_ms: u128,
    pub size_bytes: usize,
    pub headers: Vec<(String, String)>,
    pub raw_body: String,
    pub pretty_body: String,
    pub is_json: bool,
    pub assertion_results: Vec<AssertionResult>,
    pub captured_vars: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct CollectionRunItem {
    pub request_name: String,
    pub method: HttpMethod,
    pub url: String,
    pub status: Option<u16>,
    pub elapsed_ms: u128,
    pub assertions_passed: usize,
    pub assertions_total: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CollectionRunReport {
    pub items: Vec<CollectionRunItem>,
    pub total_ms: u128,
    pub updated_vars: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct WorkspaceApiCollection {
    pub requests: Vec<ApiRequest>,
    pub environments: Vec<ApiEnvironment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnippetLang {
    #[default]
    Curl,
    JavaScriptFetch,
    PythonRequests,
    RustUreq,
}

impl SnippetLang {
    pub const ALL: [Self; 4] = [
        Self::Curl,
        Self::JavaScriptFetch,
        Self::PythonRequests,
        Self::RustUreq,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Curl => "cURL",
            Self::JavaScriptFetch => "JS (fetch)",
            Self::PythonRequests => "Python",
            Self::RustUreq => "Rust",
        }
    }
}

/// Discovers API requests (`.cjapi` or `.bru`) and environments in the workspace.
pub fn discover_workspace_collection(root: &Path) -> WorkspaceApiCollection {
    let mut requests = Vec::new();
    let mut environments = Vec::new();
    let mut visited = 0usize;
    scan_api_dir(root, root, &mut requests, &mut environments, &mut visited, 0);
    requests.sort_by(|a, b| {
        a.folder
            .cmp(&b.folder)
            .then_with(|| a.seq.cmp(&b.seq))
            .then_with(|| a.name.cmp(&b.name))
    });
    environments.sort_by(|a, b| a.name.cmp(&b.name));
    WorkspaceApiCollection {
        requests,
        environments,
    }
}

fn scan_api_dir(
    root: &Path,
    dir: &Path,
    requests: &mut Vec<ApiRequest>,
    environments: &mut Vec<ApiEnvironment>,
    visited: &mut usize,
    depth: usize,
) {
    if depth > 6 || *visited > 4_000 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        *visited += 1;
        if *visited > 4_000 {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                ".git"
                    | "target"
                    | "node_modules"
                    | "dist"
                    | "build"
                    | ".venv"
                    | "venv"
                    | "__pycache__"
            ) {
                continue;
            }
            scan_api_dir(root, &path, requests, environments, visited, depth + 1);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && (ext == "bru" || ext == "cjapi")
        {
            if name.eq_ignore_ascii_case("collection.bru")
                || name.eq_ignore_ascii_case("folder.bru")
            {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let is_env = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .is_some_and(|p| p.eq_ignore_ascii_case("environments"));
            if is_env {
                let env_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("env")
                    .to_owned();
                environments.push(parse_environment_text(&env_name, &content, Some(path)));
            } else if let Some(mut req) = parse_request_text(&content, Some(path.clone())) {
                if let Some(rel_parent) = path.parent().and_then(|p| p.strip_prefix(root).ok()) {
                    let folder = rel_parent
                        .to_string_lossy()
                        .replace('\\', "/")
                        .trim_start_matches(".creatingj/api")
                        .trim_start_matches("api-requests")
                        .trim_start_matches("bruno")
                        .trim_matches('/')
                        .to_owned();
                    req.folder = folder;
                }
                requests.push(req);
            }
        }
    }
}

/// Parses plain-text request format (fully compatible with `.bru` & `.cjapi`).
#[allow(clippy::too_many_lines)]
pub fn parse_request_text(raw: &str, file_path: Option<PathBuf>) -> Option<ApiRequest> {
    let blocks = parse_blocks(raw);
    if blocks.is_empty() {
        return None;
    }
    let mut req = ApiRequest {
        name: file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("Requisição")
            .to_owned(),
        headers: Vec::new(),
        assertions: Vec::new(),
        body_text: String::new(),
        file_path,
        ..ApiRequest::default()
    };

    let mut auth_hint = String::new();
    let mut body_hint = String::new();
    let mut has_http_block = false;

    for (block_name, body) in blocks {
        if block_name == "meta" {
            for (k, v) in parse_kv_lines(&body) {
                match k.as_str() {
                    "name" => req.name = v,
                    "seq" => req.seq = v.parse().unwrap_or(1),
                    _ => {}
                }
            }
        } else if let Some(method) = HttpMethod::from_name(&block_name) {
            has_http_block = true;
            req.method = method;
            for (k, v) in parse_kv_lines(&body) {
                match k.as_str() {
                    "url" => req.url = v,
                    "body" => body_hint = v,
                    "auth" => auth_hint = v,
                    _ => {}
                }
            }
        } else if block_name == "headers" {
            req.headers = parse_toggle_kv_lines(&body);
        } else if block_name == "params:query" || block_name == "query" {
            req.query_params = parse_toggle_kv_lines(&body);
        } else if block_name == "body:json" {
            req.body_kind = BodyKind::Json;
            req.body_text = dedent_block(&body);
        } else if block_name == "body:text" || block_name == "body:xml" {
            req.body_kind = BodyKind::Text;
            req.body_text = dedent_block(&body);
        } else if block_name == "body:form-urlencoded" {
            req.body_kind = BodyKind::FormUrlEncoded;
            req.form_fields = parse_toggle_kv_lines(&body);
        } else if block_name == "body:multipart-form" {
            req.body_kind = BodyKind::Multipart;
            req.multipart_fields = parse_toggle_kv_lines(&body)
                .into_iter()
                .map(|kv| {
                    let is_file = kv.value.starts_with("@file(") && kv.value.ends_with(')');
                    let clean_val = if is_file {
                        kv.value
                            .trim_start_matches("@file(")
                            .trim_end_matches(')')
                            .to_owned()
                    } else {
                        kv.value
                    };
                    MultipartField {
                        enabled: kv.enabled,
                        key: kv.key,
                        value: clean_val,
                        is_file,
                    }
                })
                .collect();
        } else if block_name == "body:graphql" {
            req.body_kind = BodyKind::GraphQl;
            req.body_text = dedent_block(&body);
        } else if block_name == "body:graphql:vars" {
            req.graphql_variables = dedent_block(&body);
        } else if block_name == "auth:bearer" {
            let mut token = String::new();
            for (k, v) in parse_kv_lines(&body) {
                if k == "token" {
                    token = v;
                }
            }
            req.auth = AuthConfig::Bearer { token };
        } else if block_name == "auth:basic" {
            let mut username = String::new();
            let mut password = String::new();
            for (k, v) in parse_kv_lines(&body) {
                match k.as_str() {
                    "username" => username = v,
                    "password" => password = v,
                    _ => {}
                }
            }
            req.auth = AuthConfig::Basic { username, password };
        } else if block_name == "auth:apikey" {
            let mut key = String::new();
            let mut value = String::new();
            let mut in_query = false;
            for (k, v) in parse_kv_lines(&body) {
                match k.as_str() {
                    "key" => key = v,
                    "value" => value = v,
                    "placement" => in_query = v.eq_ignore_ascii_case("queryparams"),
                    _ => {}
                }
            }
            req.auth = AuthConfig::ApiKey {
                key,
                value,
                in_query,
            };
        } else if block_name == "vars:pre-request" || block_name == "vars" {
            for (k, v) in parse_kv_lines(&body) {
                req.vars.insert(k, v);
            }
        } else if block_name == "vars:post-response" {
            for (k, v) in parse_kv_lines(&body) {
                req.captures.push(PostResponseCapture {
                    var_name: k,
                    expr: v,
                });
            }
        } else if block_name == "assert" {
            for (k, v) in parse_kv_lines(&body) {
                req.assertions.push(BruAssertion {
                    expr: k,
                    expectation: v,
                });
            }
        }
    }

    if !has_http_block {
        return None;
    }
    if auth_hint == "none" {
        req.auth = AuthConfig::None;
    }
    if body_hint == "none"
        && req.body_text.trim().is_empty()
        && req.form_fields.is_empty()
        && req.multipart_fields.is_empty()
    {
        req.body_kind = BodyKind::None;
    }
    Some(req)
}

/// Parses an environment file (`vars { ... }` and `vars:secret [ ... ]`).
pub fn parse_environment_text(
    name: &str,
    raw: &str,
    file_path: Option<PathBuf>,
) -> ApiEnvironment {
    let mut vars = BTreeMap::new();
    let mut secret_keys = Vec::new();
    for (block_name, body) in parse_blocks(raw) {
        if block_name == "vars" {
            for (k, v) in parse_kv_lines(&body) {
                vars.insert(k, v);
            }
        }
    }
    if let Some(start) = raw.find("vars:secret [")
        && let Some(end) = raw[start..].find(']')
    {
        let inner = &raw[start + "vars:secret [".len()..start + end];
        for line in inner.lines() {
            let key = line.trim().trim_end_matches(',').trim();
            if !key.is_empty() {
                secret_keys.push(key.to_owned());
            }
        }
    }
    ApiEnvironment {
        name: name.to_owned(),
        vars,
        secret_keys,
        file_path,
    }
}

/// Serializes an environment into Git-friendly plain-text format.
pub fn serialize_environment_text(env: &ApiEnvironment) -> String {
    let mut out = String::from("vars {\n");
    for (k, v) in &env.vars {
        if !k.trim().is_empty() {
            let _ = writeln!(out, "  {}: {}", k.trim(), v.trim());
        }
    }
    out.push_str("}\n");
    if !env.secret_keys.is_empty() {
        out.push_str("\nvars:secret [\n");
        for s in &env.secret_keys {
            let _ = writeln!(out, "  {s}");
        }
        out.push_str("]\n");
    }
    out
}

/// Saves an environment into `<root>/.creatingj/api/environments/<name>.cjapi` (or existing path).
pub fn save_environment(root: &Path, env: &mut ApiEnvironment) -> Result<PathBuf, HttpClientError> {
    let target = if let Some(existing) = &env.file_path {
        existing.clone()
    } else {
        let dir = root.join(".creatingj").join("api").join("environments");
        fs::create_dir_all(&dir)?;
        let slug = sanitize_slug(&env.name, "local");
        dir.join(format!("{slug}.cjapi"))
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, serialize_environment_text(env))?;
    env.file_path = Some(target.clone());
    Ok(target)
}

/// Serializes an `ApiRequest` to clean Git-friendly plain-text format.
#[allow(clippy::too_many_lines)]
pub fn serialize_request_text(req: &ApiRequest) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "meta {{\n  name: {}\n  type: http\n  seq: {}\n}}\n",
        req.name.trim(),
        req.seq.max(1)
    );
    let _ = writeln!(
        out,
        "{} {{\n  url: {}\n  body: {}\n  auth: {}\n}}\n",
        req.method.bru_block_name(),
        req.url.trim(),
        req.body_kind.bru_label(),
        req.auth.bru_label()
    );

    if !req.query_params.is_empty() {
        out.push_str("params:query {\n");
        for item in &req.query_params {
            if item.key.trim().is_empty() {
                continue;
            }
            let prefix = if item.enabled { "" } else { "~" };
            let _ = writeln!(out, "  {prefix}{}: {}", item.key.trim(), item.value.trim());
        }
        out.push_str("}\n\n");
    }

    if !req.headers.is_empty() {
        out.push_str("headers {\n");
        for item in &req.headers {
            if item.key.trim().is_empty() {
                continue;
            }
            let prefix = if item.enabled { "" } else { "~" };
            let _ = writeln!(out, "  {prefix}{}: {}", item.key.trim(), item.value.trim());
        }
        out.push_str("}\n\n");
    }

    match &req.auth {
        AuthConfig::None => {}
        AuthConfig::Bearer { token } => {
            let _ = writeln!(out, "auth:bearer {{\n  token: {}\n}}\n", token.trim());
        }
        AuthConfig::Basic { username, password } => {
            let _ = writeln!(
                out,
                "auth:basic {{\n  username: {}\n  password: {}\n}}\n",
                username.trim(),
                password.trim()
            );
        }
        AuthConfig::ApiKey {
            key,
            value,
            in_query,
        } => {
            let placement = if *in_query { "queryparams" } else { "header" };
            let _ = writeln!(
                out,
                "auth:apikey {{\n  key: {}\n  value: {}\n  placement: {placement}\n}}\n",
                key.trim(),
                value.trim()
            );
        }
    }

    match req.body_kind {
        BodyKind::None => {}
        BodyKind::Json => {
            out.push_str("body:json {\n");
            for line in req.body_text.lines() {
                let _ = writeln!(out, "  {line}");
            }
            out.push_str("}\n\n");
        }
        BodyKind::Text => {
            out.push_str("body:text {\n");
            for line in req.body_text.lines() {
                let _ = writeln!(out, "  {line}");
            }
            out.push_str("}\n\n");
        }
        BodyKind::FormUrlEncoded => {
            out.push_str("body:form-urlencoded {\n");
            for f in &req.form_fields {
                if !f.key.trim().is_empty() {
                    let prefix = if f.enabled { "" } else { "~" };
                    let _ = writeln!(out, "  {prefix}{}: {}", f.key.trim(), f.value.trim());
                }
            }
            out.push_str("}\n\n");
        }
        BodyKind::Multipart => {
            out.push_str("body:multipart-form {\n");
            for f in &req.multipart_fields {
                if !f.key.trim().is_empty() {
                    let prefix = if f.enabled { "" } else { "~" };
                    if f.is_file {
                        let _ = writeln!(out, "  {prefix}{}: @file({})", f.key.trim(), f.value.trim());
                    } else {
                        let _ = writeln!(out, "  {prefix}{}: {}", f.key.trim(), f.value.trim());
                    }
                }
            }
            out.push_str("}\n\n");
        }
        BodyKind::GraphQl => {
            out.push_str("body:graphql {\n");
            for line in req.body_text.lines() {
                let _ = writeln!(out, "  {line}");
            }
            out.push_str("}\n\n");
            if !req.graphql_variables.trim().is_empty() {
                out.push_str("body:graphql:vars {\n");
                for line in req.graphql_variables.lines() {
                    let _ = writeln!(out, "  {line}");
                }
                out.push_str("}\n\n");
            }
        }
    }

    if !req.captures.is_empty() {
        out.push_str("vars:post-response {\n");
        for cap in &req.captures {
            if !cap.var_name.trim().is_empty() && !cap.expr.trim().is_empty() {
                let _ = writeln!(out, "  {}: {}", cap.var_name.trim(), cap.expr.trim());
            }
        }
        out.push_str("}\n\n");
    }

    if !req.assertions.is_empty() {
        out.push_str("assert {\n");
        for a in &req.assertions {
            if !a.expr.trim().is_empty() {
                let _ = writeln!(out, "  {}: {}", a.expr.trim(), a.expectation.trim());
            }
        }
        out.push_str("}\n");
    }

    out.trim_end().to_owned() + "\n"
}

/// Saves an `ApiRequest` into `.creatingj/api/` (respecting subfolders and existing `.bru`/`.cjapi` paths).
pub fn save_request(root: &Path, req: &mut ApiRequest) -> Result<PathBuf, HttpClientError> {
    let target = if let Some(existing) = &req.file_path {
        existing.clone()
    } else {
        let mut dir = root.join(".creatingj").join("api");
        let clean_folder = req.folder.trim().trim_matches(['/', '\\']);
        if !clean_folder.is_empty() {
            for seg in clean_folder.split(['/', '\\']) {
                let safe = sanitize_slug(seg, "pasta");
                dir = dir.join(safe);
            }
        }
        fs::create_dir_all(&dir)?;
        let slug = sanitize_slug(&req.name, "request");
        dir.join(format!("{slug}.cjapi"))
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, serialize_request_text(req))?;
    req.file_path = Some(target.clone());
    Ok(target)
}

pub fn delete_request_file(path: &Path) -> Result<(), HttpClientError> {
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Parses a `curl` command pasted from DevTools/Swagger/docs into an `ApiRequest`.
#[allow(clippy::too_many_lines)]
pub fn parse_curl_command(raw: &str) -> Result<ApiRequest, HttpClientError> {
    let cleaned = raw
        .replace("\\\r\n", " ")
        .replace("\\\n", " ")
        .replace("^\r\n", " ")
        .replace("^\n", " ");
    let tokens = shell_split(&cleaned);
    if tokens.is_empty() {
        return Err(HttpClientError::InvalidImport("Comando cURL vazio.".to_owned()));
    }

    let mut req = ApiRequest {
        name: "Importado via cURL".to_owned(),
        headers: Vec::new(),
        assertions: vec![BruAssertion {
            expr: "res.status".to_owned(),
            expectation: "eq 200".to_owned(),
        }],
        ..ApiRequest::default()
    };
    req.url.clear();

    let mut explicit_method = false;
    let mut i = 0;
    if tokens.first().is_some_and(|t| t.eq_ignore_ascii_case("curl")) {
        i = 1;
    }

    while i < tokens.len() {
        let tok = &tokens[i];
        match tok.as_str() {
            "-X" | "--request" => {
                if let Some(m) = tokens.get(i + 1).and_then(|s| HttpMethod::from_name(s)) {
                    req.method = m;
                    explicit_method = true;
                }
                i += 2;
            }
            "-H" | "--header" => {
                if let Some(h) = tokens.get(i + 1)
                    && let Some((k, v)) = h.split_once(':')
                {
                    let key = k.trim();
                    let val = v.trim();
                    if key.eq_ignore_ascii_case("authorization")
                        && let Some(bearer) = val.strip_prefix("Bearer ")
                    {
                        req.auth = AuthConfig::Bearer {
                            token: bearer.trim().to_owned(),
                        };
                    } else {
                        req.headers.push(KeyValueItem {
                            enabled: true,
                            key: key.to_owned(),
                            value: val.to_owned(),
                        });
                    }
                }
                i += 2;
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-urlencode" => {
                if let Some(data) = tokens.get(i + 1) {
                    if !explicit_method {
                        req.method = HttpMethod::Post;
                    }
                    let trimmed = data.trim();
                    if serde_json::from_str::<Value>(trimmed).is_ok() {
                        req.body_kind = BodyKind::Json;
                        req.body_text = serde_json::from_str::<Value>(trimmed)
                            .and_then(|v| serde_json::to_string_pretty(&v))
                            .unwrap_or_else(|_| trimmed.to_owned());
                    } else {
                        req.body_kind = BodyKind::Text;
                        trimmed.clone_into(&mut req.body_text);
                    }
                }
                i += 2;
            }
            "-u" | "--user" => {
                if let Some(cred) = tokens.get(i + 1) {
                    let (u, p) = cred.split_once(':').unwrap_or((cred.as_str(), ""));
                    req.auth = AuthConfig::Basic {
                        username: u.to_owned(),
                        password: p.to_owned(),
                    };
                }
                i += 2;
            }
            "--url" => {
                if let Some(u) = tokens.get(i + 1) {
                    req.url.clone_from(u);
                }
                i += 2;
            }
            other if !other.starts_with('-') && req.url.is_empty() => {
                other.clone_into(&mut req.url);
                i += 1;
            }
            _ => i += 1,
        }
    }

    if req.url.is_empty() {
        return Err(HttpClientError::InvalidImport(
            "Nenhuma URL encontrada no comando cURL.".to_owned(),
        ));
    }
    if let Some(last_seg) = req
        .url
        .split('?')
        .next()
        .and_then(|u| u.trim_end_matches('/').rsplit('/').next())
        && !last_seg.is_empty()
    {
        req.name = format!("{} /{last_seg}", req.method.as_str());
    }
    Ok(req)
}

/// Imports a Postman Collection v2.1 JSON export into a list of `ApiRequest`s.
pub fn import_postman_collection(raw_json: &str) -> Result<Vec<ApiRequest>, HttpClientError> {
    let root: Value = serde_json::from_str(raw_json)
        .map_err(|e| HttpClientError::InvalidImport(format!("JSON inválido: {e}")))?;
    let items = root
        .get("item")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            HttpClientError::InvalidImport("Campo 'item' ausente no JSON do Postman.".to_owned())
        })?;
    let mut out = Vec::new();
    collect_postman_items(items, "", &mut out);
    if out.is_empty() {
        return Err(HttpClientError::InvalidImport(
            "Nenhuma requisição encontrada na coleção Postman.".to_owned(),
        ));
    }
    Ok(out)
}

fn collect_postman_items(items: &[Value], folder: &str, out: &mut Vec<ApiRequest>) {
    for item in items {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Requisição")
            .to_owned();
        if let Some(children) = item.get("item").and_then(Value::as_array) {
            let next_folder = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            collect_postman_items(children, &next_folder, out);
            continue;
        }
        let Some(req_obj) = item.get("request") else {
            continue;
        };
        let method = req_obj
            .get("method")
            .and_then(Value::as_str)
            .and_then(HttpMethod::from_name)
            .unwrap_or(HttpMethod::Get);
        let url = match req_obj.get("url") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Object(obj)) => obj
                .get("raw")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            _ => String::new(),
        };
        let mut headers = Vec::new();
        if let Some(hdrs) = req_obj.get("header").and_then(Value::as_array) {
            for h in hdrs {
                let k = h.get("key").and_then(Value::as_str).unwrap_or("");
                let v = h.get("value").and_then(Value::as_str).unwrap_or("");
                let disabled = h.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                if !k.is_empty() {
                    headers.push(KeyValueItem {
                        enabled: !disabled,
                        key: k.to_owned(),
                        value: v.to_owned(),
                    });
                }
            }
        }
        let mut body_kind = BodyKind::None;
        let mut body_text = String::new();
        if let Some(body) = req_obj.get("body")
            && let Some(mode) = body.get("mode").and_then(Value::as_str)
            && mode == "raw"
            && let Some(raw_body) = body.get("raw").and_then(Value::as_str)
        {
            body_kind = if serde_json::from_str::<Value>(raw_body).is_ok() {
                BodyKind::Json
            } else {
                BodyKind::Text
            };
            raw_body.clone_into(&mut body_text);
        }
        out.push(ApiRequest {
            name,
            folder: folder.to_owned(),
            seq: out.len() + 1,
            method,
            url,
            headers,
            body_kind,
            body_text,
            ..ApiRequest::default()
        });
    }
}

/// Interpolates `{{var}}` placeholders using environment & request variables.
pub fn interpolate_vars(input: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = input.to_owned();
    for (k, v) in vars {
        let token = format!("{{{{{k}}}}}");
        if out.contains(&token) {
            out = out.replace(&token, v);
        }
    }
    out
}

/// Executes an `ApiRequest`, evaluates assertions, and extracts post-response variables.
#[allow(clippy::too_many_lines)]
pub fn execute_request(
    req: &ApiRequest,
    env_vars: &BTreeMap<String, String>,
) -> Result<HttpExecutionResponse, HttpClientError> {
    let mut merged_vars = env_vars.clone();
    for (k, v) in &req.vars {
        merged_vars.insert(k.clone(), v.clone());
    }

    let mut url = interpolate_vars(req.url.trim(), &merged_vars);
    if url.is_empty() {
        return Err(HttpClientError::InvalidUrl("URL vazia".to_owned()));
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        url = format!("http://{url}");
    }

    let mut active_params: Vec<(String, String)> = req
        .query_params
        .iter()
        .filter(|p| p.enabled && !p.key.trim().is_empty())
        .map(|p| {
            (
                interpolate_vars(p.key.trim(), &merged_vars),
                interpolate_vars(p.value.trim(), &merged_vars),
            )
        })
        .collect();

    let mut headers: Vec<(String, String)> = req
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.trim().is_empty())
        .map(|h| {
            (
                interpolate_vars(h.key.trim(), &merged_vars),
                interpolate_vars(h.value.trim(), &merged_vars),
            )
        })
        .collect();

    match &req.auth {
        AuthConfig::None => {}
        AuthConfig::Bearer { token } => {
            let tok = interpolate_vars(token.trim(), &merged_vars);
            if !tok.is_empty() {
                headers.push(("Authorization".to_owned(), format!("Bearer {tok}")));
            }
        }
        AuthConfig::Basic { username, password } => {
            let u = interpolate_vars(username.trim(), &merged_vars);
            let p = interpolate_vars(password.trim(), &merged_vars);
            let encoded = STANDARD.encode(format!("{u}:{p}"));
            headers.push(("Authorization".to_owned(), format!("Basic {encoded}")));
        }
        AuthConfig::ApiKey {
            key,
            value,
            in_query,
        } => {
            let k = interpolate_vars(key.trim(), &merged_vars);
            let v = interpolate_vars(value.trim(), &merged_vars);
            if !k.is_empty() {
                if *in_query {
                    active_params.push((k, v));
                } else {
                    headers.push((k, v));
                }
            }
        }
    }

    if !active_params.is_empty() {
        let sep = if url.contains('?') { '&' } else { '?' };
        let qs: Vec<String> = active_params
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode_query(k), percent_encode_query(v)))
            .collect();
        url.push(sep);
        url.push_str(&qs.join("&"));
    }

    let body_bytes: Option<Vec<u8>> = match req.body_kind {
        BodyKind::None => None,
        BodyKind::Json => {
            ensure_content_type(&mut headers, "application/json");
            Some(interpolate_vars(&req.body_text, &merged_vars).into_bytes())
        }
        BodyKind::Text => {
            ensure_content_type(&mut headers, "text/plain; charset=utf-8");
            Some(interpolate_vars(&req.body_text, &merged_vars).into_bytes())
        }
        BodyKind::FormUrlEncoded => {
            ensure_content_type(&mut headers, "application/x-www-form-urlencoded");
            let encoded: Vec<String> = req
                .form_fields
                .iter()
                .filter(|f| f.enabled && !f.key.trim().is_empty())
                .map(|f| {
                    let k = interpolate_vars(f.key.trim(), &merged_vars);
                    let v = interpolate_vars(f.value.trim(), &merged_vars);
                    format!("{}={}", percent_encode_query(&k), percent_encode_query(&v))
                })
                .collect();
            Some(encoded.join("&").into_bytes())
        }
        BodyKind::Multipart => {
            let boundary = "----CreatingJStudioBoundary7MA4YWxkTrZu0gW";
            headers.push((
                "Content-Type".to_owned(),
                format!("multipart/form-data; boundary={boundary}"),
            ));
            Some(build_multipart_body(
                boundary,
                &req.multipart_fields,
                &merged_vars,
            )?)
        }
        BodyKind::GraphQl => {
            ensure_content_type(&mut headers, "application/json");
            let query = interpolate_vars(&req.body_text, &merged_vars);
            let vars_json: Value = serde_json::from_str(&interpolate_vars(
                &req.graphql_variables,
                &merged_vars,
            ))
            .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));
            let payload = serde_json::json!({
                "query": query,
                "variables": vars_json
            });
            Some(payload.to_string().into_bytes())
        }
    };

    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();

    let started = Instant::now();
    let response = match req.method {
        HttpMethod::Get => {
            let mut r = agent.get(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            r.call()
        }
        HttpMethod::Delete => {
            let mut r = agent.delete(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            r.call()
        }
        HttpMethod::Head => {
            let mut r = agent.head(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            r.call()
        }
        HttpMethod::Options => {
            let mut r = agent.options(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            r.call()
        }
        HttpMethod::Post => {
            let mut r = agent.post(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            if let Some(bytes) = &body_bytes {
                r.send(bytes.as_slice())
            } else {
                r.send_empty()
            }
        }
        HttpMethod::Put => {
            let mut r = agent.put(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            if let Some(bytes) = &body_bytes {
                r.send(bytes.as_slice())
            } else {
                r.send_empty()
            }
        }
        HttpMethod::Patch => {
            let mut r = agent.patch(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            if let Some(bytes) = &body_bytes {
                r.send(bytes.as_slice())
            } else {
                r.send_empty()
            }
        }
    }
    .map_err(|e| HttpClientError::Network(e.to_string()))?;

    let elapsed_ms = started.elapsed().as_millis();
    let status = response.status().as_u16();
    let status_text = response
        .status()
        .canonical_reason()
        .unwrap_or("")
        .to_owned();
    let resp_headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap_or("").to_owned()))
        .collect();

    let raw_bytes = response
        .into_body()
        .with_config()
        .limit(MAX_RESPONSE_BYTES as u64)
        .read_to_vec()
        .map_err(|e| HttpClientError::Network(e.to_string()))?;
    let size_bytes = raw_bytes.len();
    let raw_body = String::from_utf8_lossy(&raw_bytes).into_owned();

    let parsed_json: Option<Value> = serde_json::from_str(&raw_body).ok();
    let (is_json, pretty_body) = if let Some(val) = &parsed_json {
        (
            true,
            serde_json::to_string_pretty(val).unwrap_or_else(|_| raw_body.clone()),
        )
    } else {
        (false, raw_body.clone())
    };

    let assertion_results =
        evaluate_assertions(&req.assertions, status, parsed_json.as_ref(), &raw_body);
    let captured_vars =
        extract_captures(&req.captures, status, parsed_json.as_ref(), &raw_body);

    Ok(HttpExecutionResponse {
        status,
        status_text,
        elapsed_ms,
        size_bytes,
        headers: resp_headers,
        raw_body,
        pretty_body,
        is_json,
        assertion_results,
        captured_vars,
    })
}

/// Runs a sequence of requests (Collection Runner), chaining extracted post-response variables.
pub fn run_collection_sequence(
    requests: &[ApiRequest],
    initial_vars: &BTreeMap<String, String>,
) -> CollectionRunReport {
    let mut vars = initial_vars.clone();
    let mut items = Vec::with_capacity(requests.len());
    let started = Instant::now();

    for req in requests {
        match execute_request(req, &vars) {
            Ok(resp) => {
                for (k, v) in &resp.captured_vars {
                    vars.insert(k.clone(), v.clone());
                }
                let passed = resp.assertion_results.iter().filter(|a| a.passed).count();
                items.push(CollectionRunItem {
                    request_name: req.name.clone(),
                    method: req.method,
                    url: interpolate_vars(&req.url, &vars),
                    status: Some(resp.status),
                    elapsed_ms: resp.elapsed_ms,
                    assertions_passed: passed,
                    assertions_total: resp.assertion_results.len(),
                    error: None,
                });
            }
            Err(err) => {
                items.push(CollectionRunItem {
                    request_name: req.name.clone(),
                    method: req.method,
                    url: interpolate_vars(&req.url, &vars),
                    status: None,
                    elapsed_ms: 0,
                    assertions_passed: 0,
                    assertions_total: req.assertions.len(),
                    error: Some(err.to_string()),
                });
            }
        }
    }

    CollectionRunReport {
        items,
        total_ms: started.elapsed().as_millis(),
        updated_vars: vars,
    }
}

/// Generates ready-to-use client code in cURL, JS `fetch`, Python `requests`, or Rust `ureq`.
#[allow(clippy::too_many_lines)]
pub fn to_code_snippet(
    req: &ApiRequest,
    env_vars: &BTreeMap<String, String>,
    lang: SnippetLang,
) -> String {
    let url = interpolate_vars(req.url.trim(), env_vars);
    let mut hdrs: Vec<(String, String)> = req
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.trim().is_empty())
        .map(|h| {
            (
                interpolate_vars(h.key.trim(), env_vars),
                interpolate_vars(h.value.trim(), env_vars),
            )
        })
        .collect();
    match &req.auth {
        AuthConfig::None | AuthConfig::ApiKey { in_query: true, .. } => {}
        AuthConfig::Bearer { token } => {
            hdrs.push((
                "Authorization".to_owned(),
                format!("Bearer {}", interpolate_vars(token.trim(), env_vars)),
            ));
        }
        AuthConfig::Basic { username, password } => {
            let enc = STANDARD.encode(format!(
                "{}:{}",
                interpolate_vars(username.trim(), env_vars),
                interpolate_vars(password.trim(), env_vars)
            ));
            hdrs.push(("Authorization".to_owned(), format!("Basic {enc}")));
        }
        AuthConfig::ApiKey {
            key,
            value,
            in_query: false,
        } => {
            hdrs.push((
                interpolate_vars(key.trim(), env_vars),
                interpolate_vars(value.trim(), env_vars),
            ));
        }
    }

    let body = if matches!(req.body_kind, BodyKind::Json | BodyKind::Text)
        && !req.body_text.trim().is_empty()
    {
        Some(interpolate_vars(&req.body_text, env_vars))
    } else {
        None
    };

    match lang {
        SnippetLang::Curl => {
            let mut parts = vec![format!("curl -X {} \"{url}\"", req.method.as_str())];
            for (k, v) in &hdrs {
                parts.push(format!("-H \"{k}: {v}\""));
            }
            if let Some(b) = &body {
                parts.push(format!("-d \"{}\"", b.replace('"', "\\\"")));
            }
            parts.join(" \\\n  ")
        }
        SnippetLang::JavaScriptFetch => {
            let mut out = format!(
                "const response = await fetch(\"{url}\", {{\n  method: \"{}\",\n",
                req.method.as_str()
            );
            if !hdrs.is_empty() {
                out.push_str("  headers: {\n");
                for (k, v) in &hdrs {
                    let _ = writeln!(out, "    \"{k}\": \"{v}\",");
                }
                out.push_str("  },\n");
            }
            if let Some(b) = &body {
                let _ = writeln!(out, "  body: JSON.stringify({b}),");
            }
            out.push_str("});\nconst data = await response.json();\nconsole.log(data);\n");
            out
        }
        SnippetLang::PythonRequests => {
            let mut out = String::from("import requests\n\n");
            if !hdrs.is_empty() {
                out.push_str("headers = {\n");
                for (k, v) in &hdrs {
                    let _ = writeln!(out, "    \"{k}\": \"{v}\",");
                }
                out.push_str("}\n");
            }
            let hdr_arg = if hdrs.is_empty() { "" } else { ", headers=headers" };
            let body_arg = body
                .as_ref()
                .map_or_else(String::new, |b| format!(", data=r'''{b}'''"));
            let _ = writeln!(
                out,
                "resp = requests.{}(\"{url}\"{hdr_arg}{body_arg})\nprint(resp.status_code, resp.text)",
                req.method.bru_block_name()
            );
            out
        }
        SnippetLang::RustUreq => {
            let mut out = format!(
                "let resp = ureq::{}(\"{url}\")\n",
                req.method.bru_block_name()
            );
            for (k, v) in &hdrs {
                let _ = writeln!(out, "    .header(\"{k}\", \"{v}\")");
            }
            if let Some(b) = &body {
                let _ = writeln!(out, "    .send(r#\"{b}\"#)?;");
            } else {
                out.push_str("    .call()?;\n");
            }
            out.push_str("println!(\"{}\", resp.status());\n");
            out
        }
    }
}

fn ensure_content_type(headers: &mut Vec<(String, String)>, ct: &str) {
    if !headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
    {
        headers.push(("Content-Type".to_owned(), ct.to_owned()));
    }
}

fn build_multipart_body(
    boundary: &str,
    fields: &[MultipartField],
    vars: &BTreeMap<String, String>,
) -> Result<Vec<u8>, HttpClientError> {
    let mut body = Vec::new();
    for f in fields {
        if !f.enabled || f.key.trim().is_empty() {
            continue;
        }
        let k = interpolate_vars(f.key.trim(), vars);
        let v = interpolate_vars(f.value.trim(), vars);
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        if f.is_file {
            let p = Path::new(&v);
            let fname = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("upload.bin");
            let file_bytes = fs::read(p)?;
            body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{k}\"; filename=\"{fname}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(&file_bytes);
            body.extend_from_slice(b"\r\n");
        } else {
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
            );
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(body)
}

fn extract_captures(
    captures: &[PostResponseCapture],
    status: u16,
    json_body: Option<&Value>,
    raw_body: &str,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for cap in captures {
        let name = cap.var_name.trim();
        let expr = cap.expr.trim();
        if name.is_empty() || expr.is_empty() {
            continue;
        }
        let val = resolve_expr_value(expr, status, json_body, raw_body);
        if val != "undefined" && val != "null" {
            out.push((name.to_owned(), val));
        }
    }
    out
}

pub fn evaluate_assertions(
    assertions: &[BruAssertion],
    status: u16,
    json_body: Option<&Value>,
    raw_body: &str,
) -> Vec<AssertionResult> {
    assertions
        .iter()
        .filter(|a| !a.expr.trim().is_empty())
        .map(|a| {
            let expr = a.expr.trim();
            let expectation = a.expectation.trim();
            let actual = resolve_expr_value(expr, status, json_body, raw_body);
            let passed = check_expectation(&actual, expectation);
            AssertionResult {
                expr: expr.to_owned(),
                expectation: expectation.to_owned(),
                actual,
                passed,
            }
        })
        .collect()
}

fn resolve_expr_value(
    expr: &str,
    status: u16,
    json_body: Option<&Value>,
    raw_body: &str,
) -> String {
    if expr == "res.status" {
        return status.to_string();
    }
    if expr == "res.body" {
        return raw_body.to_owned();
    }
    if let Some(path) = expr.strip_prefix("res.body.") {
        let Some(mut curr) = json_body else {
            return "undefined".to_owned();
        };
        for seg in path.split('.') {
            if let Ok(idx) = seg.parse::<usize>()
                && let Some(next) = curr.get(idx)
            {
                curr = next;
            } else if let Some(next) = curr.get(seg) {
                curr = next;
            } else {
                return "undefined".to_owned();
            }
        }
        return match curr {
            Value::Null => "null".to_owned(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
    }
    "undefined".to_owned()
}

fn check_expectation(actual: &str, expectation: &str) -> bool {
    fn strip_quotes(s: &str) -> &str {
        let t = s.trim();
        t.strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .or_else(|| t.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
            .unwrap_or(t)
    }
    if let Some(rhs) = expectation.strip_prefix("eq ") {
        actual == strip_quotes(rhs)
    } else if let Some(rhs) = expectation.strip_prefix("neq ") {
        actual != strip_quotes(rhs)
    } else if let Some(rhs) = expectation.strip_prefix("contains ") {
        actual.contains(strip_quotes(rhs))
    } else if expectation == "isDefined" {
        actual != "undefined" && actual != "null"
    } else if expectation == "isNumber" {
        actual.parse::<f64>().is_ok()
    } else if let Some(rhs) = expectation.strip_prefix("gt ") {
        actual
            .parse::<f64>()
            .ok()
            .zip(rhs.trim().parse::<f64>().ok())
            .is_some_and(|(a, b)| a > b)
    } else if let Some(rhs) = expectation.strip_prefix("lt ") {
        actual
            .parse::<f64>()
            .ok()
            .zip(rhs.trim().parse::<f64>().ok())
            .is_some_and(|(a, b)| a < b)
    } else {
        actual == strip_quotes(expectation)
    }
}

fn shell_split(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), ch) if ch == q => quote = None,
            (Some('"'), '\\') => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            (None, ch) if ch.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            (_, ch) => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let slug: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn parse_blocks(raw: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(header) = trimmed.strip_suffix('{') {
            let name = header.trim().to_owned();
            if !name.is_empty() && !name.contains(' ') {
                let mut depth = 1i32;
                let mut body = Vec::new();
                i += 1;
                while i < lines.len() {
                    let l = lines[i];
                    let lt = l.trim();
                    if lt == "}" && depth == 1 {
                        break;
                    }
                    for ch in l.chars() {
                        if ch == '{' {
                            depth += 1;
                        } else if ch == '}' {
                            depth -= 1;
                        }
                    }
                    if depth <= 0 {
                        break;
                    }
                    body.push(l);
                    i += 1;
                }
                blocks.push((name, body.join("\n")));
            }
        }
        i += 1;
    }
    blocks
}

fn parse_kv_lines(body: &str) -> Vec<(String, String)> {
    body.lines()
        .filter_map(|line| {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with("//") {
                return None;
            }
            let (k, v) = t.split_once(':')?;
            Some((k.trim().to_owned(), v.trim().to_owned()))
        })
        .collect()
}

fn parse_toggle_kv_lines(body: &str) -> Vec<KeyValueItem> {
    body.lines()
        .filter_map(|line| {
            let t = line.trim();
            if t.is_empty() {
                return None;
            }
            let (enabled, rest) = if let Some(stripped) = t.strip_prefix('~') {
                (false, stripped)
            } else {
                (true, t)
            };
            let (k, v) = rest.split_once(':')?;
            Some(KeyValueItem {
                enabled,
                key: k.trim().to_owned(),
                value: v.trim().to_owned(),
            })
        })
        .collect()
}

fn dedent_block(body: &str) -> String {
    body.lines()
        .map(|l| l.strip_prefix("  ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn imports_curl_and_postman_and_generates_snippets() {
        let curl = r#"curl -X POST "https://api.example.com/v1/users" -H "Authorization: Bearer tok123" -H "Accept: application/json" -d '{"name":"Joao"}'"#;
        let req = parse_curl_command(curl).expect("parse curl");
        assert_eq!(req.method, HttpMethod::Post);
        assert_eq!(req.url, "https://api.example.com/v1/users");
        assert_eq!(req.body_kind, BodyKind::Json);
        assert!(matches!(req.auth, AuthConfig::Bearer { ref token } if token == "tok123"));

        let py = to_code_snippet(&req, &BTreeMap::new(), SnippetLang::PythonRequests);
        assert!(py.contains("requests.post"));

        let postman = r#"{
          "info": { "name": "Demo" },
          "item": [
            {
              "name": "Auth",
              "item": [
                {
                  "name": "Login",
                  "request": {
                    "method": "POST",
                    "url": { "raw": "{{base}}/login" },
                    "body": { "mode": "raw", "raw": "{\"email\":\"a@b.com\"}" }
                  }
                }
              ]
            }
          ]
        }"#;
        let imported = import_postman_collection(postman).expect("import postman");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].folder, "Auth");
        assert_eq!(imported[0].name, "Login");
        assert_eq!(imported[0].method, HttpMethod::Post);
    }

    #[test]
    fn chains_post_response_capture_across_collection_runner() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            for idx in 0..2 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req_txt = String::from_utf8_lossy(&buf[..n]);
                    let body = if idx == 0 {
                        r#"{"accessToken":"secret-jwt-99"}"#.to_owned()
                    } else if req_txt.contains("Bearer secret-jwt-99") {
                        r#"{"user":"joao"}"#.to_owned()
                    } else {
                        r#"{"error":"unauthorized"}"#.to_owned()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        });

        let mut env = BTreeMap::new();
        env.insert("host".to_owned(), format!("http://127.0.0.1:{port}"));

        let login = ApiRequest {
            name: "Login".to_owned(),
            method: HttpMethod::Post,
            url: "{{host}}/login".to_owned(),
            captures: vec![PostResponseCapture {
                var_name: "token".to_owned(),
                expr: "res.body.accessToken".to_owned(),
            }],
            assertions: vec![BruAssertion {
                expr: "res.status".to_owned(),
                expectation: "eq 200".to_owned(),
            }],
            ..ApiRequest::default()
        };
        let profile = ApiRequest {
            name: "Profile".to_owned(),
            method: HttpMethod::Get,
            url: "{{host}}/me".to_owned(),
            auth: AuthConfig::Bearer {
                token: "{{token}}".to_owned(),
            },
            assertions: vec![BruAssertion {
                expr: "res.body.user".to_owned(),
                expectation: "eq joao".to_owned(),
            }],
            ..ApiRequest::default()
        };

        let report = run_collection_sequence(&[login, profile], &env);
        let _ = handle.join();
        assert_eq!(report.items.len(), 2);
        assert_eq!(report.items[1].assertions_passed, 1);
        assert_eq!(
            report.updated_vars.get("token").map(String::as_str),
            Some("secret-jwt-99")
        );
    }
}
