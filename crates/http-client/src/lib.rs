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

    pub fn from_bru_block(name: &str) -> Option<Self> {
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
}

impl BodyKind {
    pub fn bru_label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Json => "json",
            Self::Text => "text",
            Self::FormUrlEncoded => "formUrlEncoded",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Json => "JSON",
            Self::Text => "Text",
            Self::FormUrlEncoded => "Form URL",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AuthConfig {
    #[default]
    None,
    Bearer { token: String },
    Basic { username: String, password: String },
}

impl AuthConfig {
    pub fn bru_label(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bearer { .. } => "bearer",
            Self::Basic { .. } => "basic",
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
pub struct BruAssertion {
    pub expr: String,
    pub expectation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BruRequest {
    pub name: String,
    pub seq: usize,
    pub method: HttpMethod,
    pub url: String,
    pub query_params: Vec<KeyValueItem>,
    pub headers: Vec<KeyValueItem>,
    pub body_kind: BodyKind,
    pub body_text: String,
    pub auth: AuthConfig,
    pub vars: BTreeMap<String, String>,
    pub assertions: Vec<BruAssertion>,
    pub file_path: Option<PathBuf>,
}

impl Default for BruRequest {
    fn default() -> Self {
        Self {
            name: "Nova Requisição".to_owned(),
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
            auth: AuthConfig::None,
            vars: BTreeMap::new(),
            assertions: vec![BruAssertion {
                expr: "res.status".to_owned(),
                expectation: "eq 200".to_owned(),
            }],
            file_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BruEnvironment {
    pub name: String,
    pub vars: BTreeMap<String, String>,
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
}

#[derive(Debug, Clone)]
pub struct WorkspaceBruCollection {
    pub requests: Vec<BruRequest>,
    pub environments: Vec<BruEnvironment>,
}

/// Discovers all Bruno `.bru` requests and `environments/*.bru` files in a workspace.
pub fn discover_workspace_bru(root: &Path) -> WorkspaceBruCollection {
    let mut requests = Vec::new();
    let mut environments = Vec::new();
    let mut visited = 0usize;
    scan_bru_dir(root, &mut requests, &mut environments, &mut visited, 0);
    requests.sort_by(|a, b| a.seq.cmp(&b.seq).then_with(|| a.name.cmp(&b.name)));
    environments.sort_by(|a, b| a.name.cmp(&b.name));
    WorkspaceBruCollection {
        requests,
        environments,
    }
}

fn scan_bru_dir(
    dir: &Path,
    requests: &mut Vec<BruRequest>,
    environments: &mut Vec<BruEnvironment>,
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
                ".git" | "target" | "node_modules" | "dist" | "build" | ".venv" | "venv" | "__pycache__"
            ) {
                continue;
            }
            scan_bru_dir(&path, requests, environments, visited, depth + 1);
        } else if path.extension().and_then(|e| e.to_str()) == Some("bru") {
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
                environments.push(parse_bru_environment(&env_name, &content, Some(path)));
            } else if let Some(req) = parse_bru_request(&content, Some(path)) {
                requests.push(req);
            }
        }
    }
}

/// Parses a Bruno `.bru` request file into `BruRequest`.
#[allow(clippy::too_many_lines)]
pub fn parse_bru_request(raw: &str, file_path: Option<PathBuf>) -> Option<BruRequest> {
    let blocks = parse_bru_blocks(raw);
    if blocks.is_empty() {
        return None;
    }
    let mut req = BruRequest {
        name: file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("Request")
            .to_owned(),
        seq: 1,
        method: HttpMethod::Get,
        url: String::new(),
        query_params: Vec::new(),
        headers: Vec::new(),
        body_kind: BodyKind::None,
        body_text: String::new(),
        auth: AuthConfig::None,
        vars: BTreeMap::new(),
        assertions: Vec::new(),
        file_path,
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
        } else if let Some(method) = HttpMethod::from_bru_block(&block_name) {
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
            req.body_text = dedent_block(&body);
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
        } else if block_name == "vars:pre-request" || block_name == "vars" {
            for (k, v) in parse_kv_lines(&body) {
                req.vars.insert(k, v);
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
    if body_hint == "none" && req.body_text.trim().is_empty() {
        req.body_kind = BodyKind::None;
    }
    Some(req)
}

/// Parses a Bruno environment `.bru` file (`vars { ... }`).
pub fn parse_bru_environment(
    name: &str,
    raw: &str,
    file_path: Option<PathBuf>,
) -> BruEnvironment {
    let mut vars = BTreeMap::new();
    for (block_name, body) in parse_bru_blocks(raw) {
        if block_name == "vars" {
            for (k, v) in parse_kv_lines(&body) {
                vars.insert(k, v);
            }
        }
    }
    BruEnvironment {
        name: name.to_owned(),
        vars,
        file_path,
    }
}

/// Serializes a `BruRequest` back to standard Bruno `.bru` plain-text format.
pub fn serialize_bru_request(req: &BruRequest) -> String {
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
            for line in req.body_text.lines() {
                let _ = writeln!(out, "  {line}");
            }
            out.push_str("}\n\n");
        }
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

/// Saves a `BruRequest` as a `.bru` file on disk (creating `bruno.json` if initializing a new collection).
pub fn save_bru_request(root: &Path, req: &mut BruRequest) -> Result<PathBuf, HttpClientError> {
    let target = if let Some(existing) = &req.file_path {
        existing.clone()
    } else {
        let dir = root.join("bruno");
        fs::create_dir_all(&dir)?;
        let bruno_json = dir.join("bruno.json");
        if !bruno_json.exists() {
            fs::write(
                &bruno_json,
                "{\n  \"version\": \"1\",\n  \"name\": \"CreatingJ Collection\",\n  \"type\": \"collection\"\n}\n",
            )?;
        }
        let slug: String = req
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let file_name = if slug.trim_matches('-').is_empty() {
            "request.bru".to_owned()
        } else {
            format!("{}.bru", slug.trim_matches('-'))
        };
        dir.join(file_name)
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, serialize_bru_request(req))?;
    req.file_path = Some(target.clone());
    Ok(target)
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

/// Executes a `BruRequest` over HTTP/HTTPS using `ureq`, evaluates assertions, and formats JSON.
#[allow(clippy::too_many_lines)]
pub fn execute_bru_request(
    req: &BruRequest,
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

    let active_params: Vec<(String, String)> = req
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
    if !active_params.is_empty() {
        let sep = if url.contains('?') { '&' } else { '?' };
        let qs: Vec<String> = active_params
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode_query(k), percent_encode_query(v)))
            .collect();
        url.push(sep);
        url.push_str(&qs.join("&"));
    }

    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();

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
    }

    let body_payload = match req.body_kind {
        BodyKind::None => None,
        BodyKind::Json => {
            if !headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            {
                headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
            }
            Some(interpolate_vars(&req.body_text, &merged_vars))
        }
        BodyKind::Text => {
            if !headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            {
                headers.push(("Content-Type".to_owned(), "text/plain".to_owned()));
            }
            Some(interpolate_vars(&req.body_text, &merged_vars))
        }
        BodyKind::FormUrlEncoded => {
            if !headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            {
                headers.push((
                    "Content-Type".to_owned(),
                    "application/x-www-form-urlencoded".to_owned(),
                ));
            }
            Some(interpolate_vars(&req.body_text, &merged_vars))
        }
    };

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
            if let Some(body) = &body_payload {
                r.send(body.as_str())
            } else {
                r.send_empty()
            }
        }
        HttpMethod::Put => {
            let mut r = agent.put(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            if let Some(body) = &body_payload {
                r.send(body.as_str())
            } else {
                r.send_empty()
            }
        }
        HttpMethod::Patch => {
            let mut r = agent.patch(&url);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            if let Some(body) = &body_payload {
                r.send(body.as_str())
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

    let assertion_results = evaluate_assertions(&req.assertions, status, parsed_json.as_ref(), &raw_body);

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
    })
}

/// Evaluates Bruno `assert { ... }` rules against an HTTP response.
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

/// Generates a clean `curl` command from a `BruRequest` and active environment variables.
pub fn to_curl(req: &BruRequest, env_vars: &BTreeMap<String, String>) -> String {
    let url = interpolate_vars(req.url.trim(), env_vars);
    let mut parts = vec![format!("curl -X {} \"{}\"", req.method.as_str(), url)];
    for h in &req.headers {
        if h.enabled && !h.key.trim().is_empty() {
            let k = interpolate_vars(h.key.trim(), env_vars);
            let v = interpolate_vars(h.value.trim(), env_vars);
            parts.push(format!("-H \"{k}: {v}\""));
        }
    }
    match &req.auth {
        AuthConfig::None => {}
        AuthConfig::Bearer { token } => {
            let tok = interpolate_vars(token.trim(), env_vars);
            parts.push(format!("-H \"Authorization: Bearer {tok}\""));
        }
        AuthConfig::Basic { username, password } => {
            let u = interpolate_vars(username.trim(), env_vars);
            let p = interpolate_vars(password.trim(), env_vars);
            parts.push(format!("-u \"{u}:{p}\""));
        }
    }
    if req.body_kind != BodyKind::None && !req.body_text.trim().is_empty() {
        let body = interpolate_vars(&req.body_text, env_vars).replace('"', "\\\"");
        parts.push(format!("-d \"{body}\""));
    }
    parts.join(" \\\n  ")
}

fn parse_bru_blocks(raw: &str) -> Vec<(String, String)> {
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
    fn parses_and_roundtrips_bruno_bru_request_and_env() {
        let raw = r#"meta {
  name: Login API
  type: http
  seq: 2
}

post {
  url: {{host}}/api/v1/auth/login
  body: json
  auth: bearer
}

headers {
  Accept: application/json
  ~X-Debug: 1
}

auth:bearer {
  token: {{jwt}}
}

body:json {
  {
    "email": "dev@creatingj.dev"
  }
}

assert {
  res.status: eq 200
  res.body.ok: eq true
}
"#;
        let parsed = parse_bru_request(raw, None).expect("parse bru");
        assert_eq!(parsed.name, "Login API");
        assert_eq!(parsed.seq, 2);
        assert_eq!(parsed.method, HttpMethod::Post);
        assert_eq!(parsed.url, "{{host}}/api/v1/auth/login");
        assert_eq!(parsed.headers.len(), 2);
        assert!(!parsed.headers[1].enabled);
        assert_eq!(parsed.body_kind, BodyKind::Json);
        assert_eq!(parsed.assertions.len(), 2);

        let serialized = serialize_bru_request(&parsed);
        let reparsed = parse_bru_request(&serialized, None).expect("reparse bru");
        assert_eq!(reparsed.name, parsed.name);
        assert_eq!(reparsed.method, parsed.method);
        assert_eq!(reparsed.assertions, parsed.assertions);

        let env = parse_bru_environment(
            "prod",
            "vars {\n  host: https://api.example.com\n  jwt: abc\n}\n",
            None,
        );
        assert_eq!(
            interpolate_vars(&parsed.url, &env.vars),
            "https://api.example.com/api/v1/auth/login"
        );
    }

    #[test]
    fn executes_real_http_request_and_evaluates_bruno_assertions() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let body = r#"{"status":"UP","service":"creatingj"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let mut env = BTreeMap::new();
        env.insert("base".to_owned(), format!("http://127.0.0.1:{port}"));
        let req = BruRequest {
            name: "Health".to_owned(),
            method: HttpMethod::Get,
            url: "{{base}}/health".to_owned(),
            assertions: vec![
                BruAssertion {
                    expr: "res.status".to_owned(),
                    expectation: "eq 200".to_owned(),
                },
                BruAssertion {
                    expr: "res.body.status".to_owned(),
                    expectation: "eq UP".to_owned(),
                },
                BruAssertion {
                    expr: "res.body.service".to_owned(),
                    expectation: "contains creating".to_owned(),
                },
            ],
            ..BruRequest::default()
        };

        let res = execute_bru_request(&req, &env).expect("execute http");
        let _ = handle.join();
        assert_eq!(res.status, 200);
        assert!(res.is_json);
        assert_eq!(res.assertion_results.len(), 3);
        assert!(res.assertion_results.iter().all(|a| a.passed));
    }
}
