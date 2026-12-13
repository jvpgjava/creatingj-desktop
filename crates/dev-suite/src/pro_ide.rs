use creatingj_http_client::{
    ApiRequest, BruAssertion, CookieJar, HttpMethod, PostResponseCapture,
    execute_request_with_cookies, interpolate_vars,
};
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn quiet_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

// ---------------------------------------------------------------------------
// 1. Project-Wide Symbol Rename (Word-boundary safe multi-file refactor)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RenamePreviewHit {
    pub path: PathBuf,
    pub rel_path: String,
    pub line: usize,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone)]
pub struct RenameApplySummary {
    pub files_modified: usize,
    pub replacements: usize,
}

fn build_symbol_regex(symbol: &str) -> Result<Regex, String> {
    let trimmed = symbol.trim();
    if trimmed.is_empty() {
        return Err("Informe o nome do símbolo original.".to_owned());
    }
    let pattern = format!(r"\b{}\b", regex::escape(trimmed));
    Regex::new(&pattern).map_err(|e| format!("Símbolo inválido: {e}"))
}

/// Previews all word-boundary occurrences of `old_name` across workspace source files.
pub fn preview_symbol_rename(
    root: &Path,
    old_name: &str,
    new_name: &str,
) -> Result<Vec<RenamePreviewHit>, String> {
    let re = build_symbol_regex(old_name)?;
    let new_trim = new_name.trim();
    if new_trim.is_empty() {
        return Err("Informe o novo nome do símbolo.".to_owned());
    }
    let mut hits = Vec::new();
    let mut visited = 0usize;
    walk_source_files(root, root, &mut visited, 0, &mut |path, rel| {
        if hits.len() >= 400 {
            return;
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        if !re.is_match(&raw) {
            return;
        }
        for (idx, line) in raw.lines().enumerate() {
            if re.is_match(line) {
                let replaced = re.replace_all(line, new_trim).into_owned();
                hits.push(RenamePreviewHit {
                    path: path.to_path_buf(),
                    rel_path: rel.to_owned(),
                    line: idx + 1,
                    before: line.trim().to_owned(),
                    after: replaced.trim().to_owned(),
                });
                if hits.len() >= 400 {
                    return;
                }
            }
        }
    });
    Ok(hits)
}

/// Applies a word-boundary multi-file symbol rename across the workspace.
pub fn apply_symbol_rename(
    root: &Path,
    old_name: &str,
    new_name: &str,
) -> Result<RenameApplySummary, String> {
    let re = build_symbol_regex(old_name)?;
    let new_trim = new_name.trim();
    if new_trim.is_empty() {
        return Err("Informe o novo nome do símbolo.".to_owned());
    }
    let mut files_modified = 0usize;
    let mut replacements = 0usize;
    let mut visited = 0usize;
    let mut write_err: Option<String> = None;

    walk_source_files(root, root, &mut visited, 0, &mut |path, _| {
        if write_err.is_some() {
            return;
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        let count = re.find_iter(&raw).count();
        if count == 0 {
            return;
        }
        let updated = re.replace_all(&raw, new_trim);
        if let Err(err) = fs::write(path, updated.as_ref()) {
            write_err = Some(format!("Erro ao escrever {}: {err}", path.display()));
            return;
        }
        files_modified += 1;
        replacements += count;
    });

    if let Some(err) = write_err {
        return Err(err);
    }
    Ok(RenameApplySummary {
        files_modified,
        replacements,
    })
}

fn walk_source_files(
    root: &Path,
    dir: &Path,
    visited: &mut usize,
    depth: usize,
    on_file: &mut impl FnMut(&Path, &str),
) {
    if depth > 7 || *visited > 3_500 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        *visited += 1;
        if *visited > 3_500 {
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
                    | ".idea"
                    | ".vscode"
                    | "out"
            ) {
                continue;
            }
            walk_source_files(root, &path, visited, depth + 1, on_file);
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 256 * 1024 {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        on_file(&path, &rel);
    }
}

// ---------------------------------------------------------------------------
// 2. GitHub Pull Requests & Issues Panel
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubRepoSlug {
    pub owner: String,
    pub repo: String,
}

#[derive(Debug, Clone)]
pub struct GitHubPr {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub url: String,
    pub draft: bool,
}

#[derive(Debug, Clone)]
pub struct GitHubIssue {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub labels: Vec<String>,
    pub url: String,
}

/// Parses a GitHub `owner/repo` slug from SSH or HTTPS remote URLs.
pub fn parse_github_remote_url(remote: &str) -> Option<GitHubRepoSlug> {
    let t = remote.trim().trim_end_matches(".git").trim_end_matches('/');
    let rest = t
        .strip_prefix("https://github.com/")
        .or_else(|| t.strip_prefix("http://github.com/"))
        .or_else(|| t.strip_prefix("git@github.com:"))
        .or_else(|| t.strip_prefix("ssh://git@github.com/"))?;
    let mut parts = rest.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(GitHubRepoSlug {
        owner: owner.to_owned(),
        repo: repo.to_owned(),
    })
}

/// Detects the GitHub `owner/repo` from `.git` remote `origin` in the workspace.
pub fn detect_github_repo(root: &Path) -> Option<GitHubRepoSlug> {
    let out = quiet_cmd("git")
        .current_dir(root)
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let url = String::from_utf8_lossy(&out.stdout);
    parse_github_remote_url(&url)
}

/// Fetches open Pull Requests via GitHub REST API (or `gh` CLI when available).
pub fn fetch_github_prs(
    slug: &GitHubRepoSlug,
    token: Option<&str>,
) -> Result<Vec<GitHubPr>, String> {
    let url = format!(
        "https://api.github.com/repos/{}/{}/pulls?state=open&per_page=25",
        slug.owner, slug.repo
    );
    let val = github_api_get(&url, token)?;
    let arr = val
        .as_array()
        .ok_or_else(|| "Resposta inesperada da API GitHub (PRs).".to_owned())?;
    Ok(arr
        .iter()
        .map(|p| GitHubPr {
            number: p.get("number").and_then(Value::as_u64).unwrap_or(0),
            title: p
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            author: p
                .get("user")
                .and_then(|u| u.get("login"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
            head_ref: p
                .get("head")
                .and_then(|h| h.get("ref"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            base_ref: p
                .get("base")
                .and_then(|b| b.get("ref"))
                .and_then(Value::as_str)
                .unwrap_or("main")
                .to_owned(),
            url: p
                .get("html_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            draft: p.get("draft").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect())
}

/// Fetches open Issues (excluding PRs) via GitHub REST API.
pub fn fetch_github_issues(
    slug: &GitHubRepoSlug,
    token: Option<&str>,
) -> Result<Vec<GitHubIssue>, String> {
    let url = format!(
        "https://api.github.com/repos/{}/{}/issues?state=open&per_page=25",
        slug.owner, slug.repo
    );
    let val = github_api_get(&url, token)?;
    let arr = val
        .as_array()
        .ok_or_else(|| "Resposta inesperada da API GitHub (Issues).".to_owned())?;
    Ok(arr
        .iter()
        .filter(|i| i.get("pull_request").is_none())
        .map(|i| GitHubIssue {
            number: i.get("number").and_then(Value::as_u64).unwrap_or(0),
            title: i
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            author: i
                .get("user")
                .and_then(|u| u.get("login"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
            labels: i
                .get("labels")
                .and_then(Value::as_array)
                .map_or_default(|ls| {
                    ls.iter()
                        .filter_map(|l| l.get("name").and_then(Value::as_str).map(str::to_owned))
                        .collect()
                }),
            url: i
                .get("html_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        })
        .collect())
}

fn github_api_get(url: &str, token: Option<&str>) -> Result<Value, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    let mut req = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "CreatingJ-Studio");
    if let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req
        .call()
        .map_err(|e| format!("Falha ao acessar GitHub API: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("Erro lendo resposta GitHub: {e}"))?;
    let raw = String::from_utf8_lossy(&bytes);
    if status >= 400 {
        return Err(format!("GitHub HTTP {status}: {raw}"));
    }
    serde_json::from_str(&raw).map_err(|e| format!("JSON GitHub inválido: {e}"))
}

/// Checks out a GitHub PR branch locally (`git fetch origin pull/<N>/head:pr-<N> && git checkout pr-<N>`).
pub fn checkout_github_pr(root: &Path, pr_number: u64) -> Result<String, String> {
    let branch = format!("pr-{pr_number}");
    let refspec = format!("pull/{pr_number}/head:{branch}");
    let fetch = quiet_cmd("git")
        .current_dir(root)
        .args(["fetch", "origin", &refspec])
        .output()
        .map_err(|e| format!("Erro git fetch PR: {e}"))?;
    if !fetch.status.success() {
        return Err(String::from_utf8_lossy(&fetch.stderr).trim().to_owned());
    }
    let co = quiet_cmd("git")
        .current_dir(root)
        .args(["checkout", &branch])
        .output()
        .map_err(|e| format!("Erro git checkout PR: {e}"))?;
    if !co.status.success() {
        return Err(String::from_utf8_lossy(&co.stderr).trim().to_owned());
    }
    Ok(format!("PR #{pr_number} carregado na branch '{branch}'."))
}

// ---------------------------------------------------------------------------
// 3. Integrated Lightweight E2E Flow Runner (Zero Playwright/Node overhead)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum E2eStepKind {
    #[default]
    HttpCheck,
    PageSmoke,
    CliCommand,
}

impl E2eStepKind {
    pub const ALL: [Self; 3] = [Self::HttpCheck, Self::PageSmoke, Self::CliCommand];

    pub fn label(self) -> &'static str {
        match self {
            Self::HttpCheck => "API / HTTP",
            Self::PageSmoke => "Página Web (Smoke)",
            Self::CliCommand => "Comando / Teste CLI",
        }
    }
}

#[derive(Debug, Clone)]
pub struct E2eFlowStep {
    pub name: String,
    pub kind: E2eStepKind,
    pub method: HttpMethod,
    pub target: String,
    pub body_json: String,
    pub expected_status: u16,
    pub must_contain: String,
    pub capture_var: String,
    pub capture_expr: String,
}

impl Default for E2eFlowStep {
    fn default() -> Self {
        Self {
            name: "Healthcheck API".to_owned(),
            kind: E2eStepKind::HttpCheck,
            method: HttpMethod::Get,
            target: "https://api-creatingj.jgnx.com.br/actuator/health".to_owned(),
            body_json: String::new(),
            expected_status: 200,
            must_contain: "UP".to_owned(),
            capture_var: String::new(),
            capture_expr: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct E2eStepResult {
    pub step_name: String,
    pub kind: E2eStepKind,
    pub passed: bool,
    pub elapsed_ms: u128,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct E2eFlowReport {
    pub results: Vec<E2eStepResult>,
    pub total_ms: u128,
    pub captured_vars: BTreeMap<String, String>,
}

/// Runs a multi-step E2E scenario (API calls + Web page smoke assertions + Workspace CLI tests)
/// sharing cookies and captured variables between steps with zero external Playwright/Node dependencies.
#[allow(clippy::too_many_lines)]
pub fn run_e2e_flow(
    workspace_root: Option<&Path>,
    steps: &[E2eFlowStep],
    initial_vars: &BTreeMap<String, String>,
) -> E2eFlowReport {
    let mut vars = initial_vars.clone();
    let mut jar = CookieJar::default();
    let mut results = Vec::with_capacity(steps.len());
    let started_all = Instant::now();

    for step in steps {
        let step_start = Instant::now();
        match step.kind {
            E2eStepKind::HttpCheck | E2eStepKind::PageSmoke => {
                let mut assertions = Vec::new();
                if step.expected_status > 0 {
                    assertions.push(BruAssertion {
                        expr: "res.status".to_owned(),
                        expectation: format!("eq {}", step.expected_status),
                    });
                }
                if !step.must_contain.trim().is_empty() {
                    assertions.push(BruAssertion {
                        expr: "res.body".to_owned(),
                        expectation: format!("contains {}", step.must_contain.trim()),
                    });
                }
                let mut captures = Vec::new();
                if !step.capture_var.trim().is_empty() && !step.capture_expr.trim().is_empty() {
                    captures.push(PostResponseCapture {
                        var_name: step.capture_var.trim().to_owned(),
                        expr: step.capture_expr.trim().to_owned(),
                    });
                }
                let body_kind = if step.body_json.trim().is_empty() {
                    creatingj_http_client::BodyKind::None
                } else {
                    creatingj_http_client::BodyKind::Json
                };
                let req = ApiRequest {
                    name: step.name.clone(),
                    method: if step.kind == E2eStepKind::PageSmoke {
                        HttpMethod::Get
                    } else {
                        step.method
                    },
                    url: step.target.clone(),
                    body_kind,
                    body_text: step.body_json.clone(),
                    assertions,
                    captures,
                    ..ApiRequest::default()
                };
                match execute_request_with_cookies(&req, &vars, &mut jar) {
                    Ok(resp) => {
                        for (k, v) in &resp.captured_vars {
                            vars.insert(k.clone(), v.clone());
                        }
                        let all_ok = resp.assertion_results.iter().all(|a| a.passed);
                        let detail = if all_ok {
                            format!(
                                "HTTP {} · {} ms · {} assert(s) OK",
                                resp.status,
                                resp.elapsed_ms,
                                resp.assertion_results.len()
                            )
                        } else {
                            let fails: Vec<String> = resp
                                .assertion_results
                                .iter()
                                .filter(|a| !a.passed)
                                .map(|a| format!("{} esperava '{}'", a.expr, a.expectation))
                                .collect();
                            format!("HTTP {} · Falhou: {}", resp.status, fails.join("; "))
                        };
                        results.push(E2eStepResult {
                            step_name: step.name.clone(),
                            kind: step.kind,
                            passed: all_ok,
                            elapsed_ms: step_start.elapsed().as_millis(),
                            detail,
                        });
                    }
                    Err(err) => {
                        results.push(E2eStepResult {
                            step_name: step.name.clone(),
                            kind: step.kind,
                            passed: false,
                            elapsed_ms: step_start.elapsed().as_millis(),
                            detail: err.to_string(),
                        });
                    }
                }
            }
            E2eStepKind::CliCommand => {
                let cmd_str = interpolate_vars(step.target.trim(), &vars);
                let (passed, detail) = run_e2e_cli_step(workspace_root, &cmd_str, &step.must_contain);
                results.push(E2eStepResult {
                    step_name: step.name.clone(),
                    kind: step.kind,
                    passed,
                    elapsed_ms: step_start.elapsed().as_millis(),
                    detail,
                });
            }
        }
    }

    E2eFlowReport {
        results,
        total_ms: started_all.elapsed().as_millis(),
        captured_vars: vars,
    }
}

fn run_e2e_cli_step(
    workspace_root: Option<&Path>,
    cmd_str: &str,
    must_contain: &str,
) -> (bool, String) {
    if cmd_str.is_empty() {
        return (false, "Comando CLI vazio.".to_owned());
    }
    #[cfg(windows)]
    let mut cmd = {
        let mut c = quiet_cmd("cmd");
        c.args(["/C", cmd_str]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = quiet_cmd("sh");
        c.args(["-c", cmd_str]);
        c
    };
    if let Some(root) = workspace_root {
        cmd.current_dir(root);
    }
    match cmd.output() {
        Ok(out) => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let exit_ok = out.status.success();
            let text_ok = must_contain.trim().is_empty() || combined.contains(must_contain.trim());
            let passed = exit_ok && text_ok;
            let preview: String = combined.trim().chars().take(160).collect();
            let detail = if passed {
                format!("Exit 0 · {preview}")
            } else if !exit_ok {
                format!("Exit {:?} · {preview}", out.status.code())
            } else {
                format!("Saída não contém '{}'", must_contain.trim())
            };
            (passed, detail)
        }
        Err(err) => (false, format!("Erro ao executar comando: {err}")),
    }
}
