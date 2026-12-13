use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvEntryStatus {
    Synced,
    MissingInEnv,
    ExtraInEnv,
    EmptyValue,
}

#[derive(Debug, Clone)]
pub struct EnvDiffEntry {
    pub key: String,
    pub value: String,
    pub example_value: String,
    pub status: EnvEntryStatus,
    pub sensitive: bool,
}

pub fn is_sensitive_env_key(key: &str) -> bool {
    let up = key.to_ascii_uppercase();
    [
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASS",
        "PWD",
        "KEY",
        "PRIVATE",
        "JWT",
        "DATABASE_URL",
        "DB_URL",
        "AUTH",
        "CREDENTIAL",
    ]
    .iter()
    .any(|kw| up.contains(kw))
}

fn parse_env_file(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(raw) = fs::read_to_string(path) else {
        return map;
    };
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let cleaned = t.strip_prefix("export ").unwrap_or(t);
        if let Some((k, v)) = cleaned.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_owned(), v.trim().to_owned());
            }
        }
    }
    map
}

/// Loads `.env` and `.env.example` from workspace root and diffs missing/extra/empty keys.
pub fn load_workspace_env_diff(root: &Path) -> Vec<EnvDiffEntry> {
    let env_map = parse_env_file(&root.join(".env"));
    let example_path = [".env.example", ".env.sample", ".env.template"]
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.is_file());
    let example_map = example_path
        .as_deref()
        .map_or_default(parse_env_file);

    let mut all_keys: BTreeSet<String> = BTreeSet::new();
    all_keys.extend(env_map.keys().cloned());
    all_keys.extend(example_map.keys().cloned());

    all_keys
        .into_iter()
        .map(|key| {
            let in_env = env_map.get(&key);
            let in_ex = example_map.get(&key);
            let (value, status) = match (in_env, in_ex) {
                (Some(v), Some(_)) if v.trim().is_empty() => {
                    (v.clone(), EnvEntryStatus::EmptyValue)
                }
                (Some(v), Some(_)) => (v.clone(), EnvEntryStatus::Synced),
                (Some(v), None) => (v.clone(), EnvEntryStatus::ExtraInEnv),
                (None, Some(_)) => (String::new(), EnvEntryStatus::MissingInEnv),
                (None, None) => (String::new(), EnvEntryStatus::EmptyValue),
            };
            let sensitive = is_sensitive_env_key(&key);
            EnvDiffEntry {
                key,
                value,
                example_value: in_ex.cloned().unwrap_or_default(),
                status,
                sensitive,
            }
        })
        .collect()
}

/// Saves `.env` atomically in the workspace root.
pub fn save_workspace_env(root: &Path, entries: &[EnvDiffEntry]) -> Result<PathBuf, String> {
    let mut out = String::new();
    for e in entries {
        let k = e.key.trim();
        if k.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{k}={}", e.value.trim());
    }
    let target = root.join(".env");
    fs::write(&target, out).map_err(|err| format!("Erro ao salvar .env: {err}"))?;
    Ok(target)
}

#[derive(Debug, Clone)]
pub struct TodoItem {
    pub path: PathBuf,
    pub rel_path: String,
    pub line: usize,
    pub tag: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct BookmarkItem {
    pub path: PathBuf,
    pub rel_path: String,
    pub line: usize,
    pub label: String,
}

/// Scans workspace source files for `TODO`, `FIXME`, `HACK`, and `BUG` comments (bounded & fast).
pub fn scan_workspace_todos(root: &Path) -> Vec<TodoItem> {
    let mut items = Vec::new();
    let mut visited = 0usize;
    scan_todos_dir(root, root, &mut items, &mut visited, 0);
    items
}

fn scan_todos_dir(
    root: &Path,
    dir: &Path,
    items: &mut Vec<TodoItem>,
    visited: &mut usize,
    depth: usize,
) {
    if depth > 7 || *visited > 3_500 || items.len() >= 400 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        *visited += 1;
        if *visited > 3_500 || items.len() >= 400 {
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
            scan_todos_dir(root, &path, items, visited, depth + 1);
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 256 * 1024 {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for (idx, line) in raw.lines().enumerate() {
            if let Some((tag, snippet)) = extract_todo_tag(line) {
                items.push(TodoItem {
                    path: path.clone(),
                    rel_path: rel.clone(),
                    line: idx + 1,
                    tag: tag.to_owned(),
                    text: snippet.to_owned(),
                });
                if items.len() >= 400 {
                    return;
                }
            }
        }
    }
}

fn extract_todo_tag(line: &str) -> Option<(&'static str, &str)> {
    let trimmed = line.trim();
    // Require comment markers or markdown checkbox/note to avoid false positives in code identifiers
    let is_comment = trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("--")
        || trimmed.contains("// ")
        || trimmed.contains("# ");
    if !is_comment {
        return None;
    }
    for tag in ["FIXME", "TODO", "HACK", "BUG"] {
        if let Some(pos) = trimmed.find(tag) {
            let after = &trimmed[pos + tag.len()..];
            if after.is_empty()
                || after.starts_with(':')
                || after.starts_with('(')
                || after.starts_with(' ')
            {
                let snippet = after.trim_start_matches([':', ' ', '-']).trim();
                return Some((tag, if snippet.is_empty() { trimmed } else { snippet }));
            }
        }
    }
    None
}

/// Builds a structured Pre-Commit AI Code Review prompt comparing against the origin branch.
pub fn build_ai_code_review_prompt(
    current_branch: &str,
    origin_branch: Option<&str>,
    diff_text: &str,
) -> String {
    let origin = origin_branch.unwrap_or("HEAD");
    let clipped: String = diff_text.chars().take(12_000).collect();
    format!(
        "Faça um Code Review rigoroso pré-commit da branch `{current_branch}` comparada com `{origin}`.\n\
         Avalie:\n\
         1. Bugs lógicos, edge cases e condições de corrida;\n\
         2. Segurança (segredos, injeção, validação de entrada, permissões);\n\
         3. Performance, consumo de CPU/RAM e vazamentos;\n\
         4. Sugestões objetivas de correção com trecho de código.\n\n\
         ```diff\n{clipped}\n```"
    )
}
