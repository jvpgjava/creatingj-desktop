use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogSeverity {
    Fatal,
    Error,
    Warn,
}

impl LogSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fatal => "FATAL",
            Self::Error => "ERROR",
            Self::Warn => "WARN",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StackFrameHit {
    pub raw_line: String,
    pub file_hint: String,
    pub line: usize,
    pub resolved_path: Option<PathBuf>,
    pub rel_path: Option<String>,
    pub in_workspace: bool,
}

#[derive(Debug, Clone)]
pub struct ErrorGroup {
    pub signature: String,
    pub sample_message: String,
    pub severity: LogSeverity,
    pub count: usize,
    pub frames: Vec<StackFrameHit>,
    pub raw_excerpt: String,
}

#[derive(Debug, Clone, Default)]
pub struct LogAnalysisReport {
    pub total_lines: usize,
    pub total_errors: usize,
    pub workspace_frames: usize,
    pub groups: Vec<ErrorGroup>,
}

struct FramePatterns {
    // Java / Kotlin: `at com.foo.Bar.baz(Bar.java:42)`
    java: Regex,
    // Python: `File "/app/views.py", line 88, in index`
    python: Regex,
    // JS / TS / Node / Rust / Go: `src/main.rs:42:9` or `(C:\proj\app.ts:15:3)`
    generic_colon: Regex,
    // C#: `in C:\proj\Service.cs:line 92`
    csharp: Regex,
    // PHP: `in /var/www/Ctrl.php on line 33`
    php: Regex,
    // Noise normalizers for error signature grouping
    uuid: Regex,
    hex: Regex,
    timestamp: Regex,
    numbers: Regex,
}

impl FramePatterns {
    fn compile() -> Self {
        Self {
            java: Regex::new(r"\(([A-Za-z0-9_$-]+\.(?:java|kt|scala|groovy)):(\d+)\)").expect("re"),
            python: Regex::new(r#"File "([^"]+)", line (\d+)"#).expect("re"),
            generic_colon: Regex::new(
                r"([A-Za-z]:\\[^:\s()<>]+|[./\\]?[A-Za-z0-9_./\\-]+\.(?:rs|ts|tsx|js|jsx|mjs|py|go|java|kt|cs|php|rb|ex|cpp|c|h|dart)):(\d+)",
            )
            .expect("re"),
            csharp: Regex::new(r"in ([^\r\n:]+(?::\\[^\r\n:]+)?\.cs):line (\d+)").expect("re"),
            php: Regex::new(r"in ([^\s]+\.php) on line (\d+)").expect("re"),
            uuid: Regex::new(
                r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
            )
            .expect("re"),
            hex: Regex::new(r"0x[0-9a-fA-F]+").expect("re"),
            timestamp: Regex::new(
                r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?|\b\d{2}:\d{2}:\d{2}\b",
            )
            .expect("re"),
            numbers: Regex::new(r"\b\d{2,}\b").expect("re"),
        }
    }
}

/// Analyzes raw production logs & stacktraces (Java, Python, Node/TS, Rust, Go, C#, PHP, Nginx),
/// groups repeated errors by normalized signature, and resolves stack frames to workspace files.
#[allow(clippy::too_many_lines)]
pub fn analyze_logs_and_stacktraces(
    raw_logs: &str,
    workspace_root: Option<&Path>,
) -> LogAnalysisReport {
    let lines: Vec<&str> = raw_logs.lines().collect();
    if lines.is_empty() {
        return LogAnalysisReport::default();
    }
    let patterns = FramePatterns::compile();
    let ws_index = workspace_root.map(build_workspace_file_index);

    let mut groups_map: BTreeMap<String, ErrorGroup> = BTreeMap::new();
    let mut current_sig: Option<String> = None;
    let mut total_errors = 0usize;
    let mut workspace_frames = 0usize;

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let frame = extract_stack_frame(trimmed, &patterns, workspace_root, ws_index.as_ref());
        let severity = detect_error_severity(trimmed);

        if let Some(sev) = severity
            && frame.is_none()
        {
            total_errors += 1;
            let sig = normalize_signature(trimmed, &patterns);
            let entry = groups_map.entry(sig.clone()).or_insert_with(|| ErrorGroup {
                signature: sig.clone(),
                sample_message: trimmed.chars().take(240).collect(),
                severity: sev,
                count: 0,
                frames: Vec::new(),
                raw_excerpt: trimmed.to_owned(),
            });
            entry.count += 1;
            if sev < entry.severity {
                entry.severity = sev;
            }
            current_sig = Some(sig);
            continue;
        }

        if let Some(f) = frame {
            if f.in_workspace {
                workspace_frames += 1;
            }
            let target_sig = current_sig.clone().unwrap_or_else(|| {
                let fallback = format!("Stacktrace em {}:{}", f.file_hint, f.line);
                groups_map.entry(fallback.clone()).or_insert_with(|| ErrorGroup {
                    signature: fallback.clone(),
                    sample_message: trimmed.chars().take(240).collect(),
                    severity: LogSeverity::Error,
                    count: 1,
                    frames: Vec::new(),
                    raw_excerpt: trimmed.to_owned(),
                });
                fallback
            });
            if let Some(grp) = groups_map.get_mut(&target_sig) {
                if grp.raw_excerpt.len() < 2_400 {
                    grp.raw_excerpt.push('\n');
                    grp.raw_excerpt.push_str(trimmed);
                }
                let already = grp
                    .frames
                    .iter()
                    .any(|x| x.file_hint == f.file_hint && x.line == f.line);
                if !already && grp.frames.len() < 40 {
                    grp.frames.push(f);
                }
            }
            continue;
        }

        // Attach Caused by / immediate context lines to current group excerpt
        if let Some(sig) = &current_sig
            && (trimmed.starts_with("Caused by:")
                || trimmed.starts_with("Traceback")
                || trimmed.starts_with("note:")
                || trimmed.starts_with("help:"))
            && let Some(grp) = groups_map.get_mut(sig)
            && grp.raw_excerpt.len() < 2_400
        {
            grp.raw_excerpt.push('\n');
            grp.raw_excerpt.push_str(trimmed);
        }
    }

    let mut groups: Vec<ErrorGroup> = groups_map.into_values().collect();
    groups.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.signature.cmp(&b.signature))
    });

    LogAnalysisReport {
        total_lines: lines.len(),
        total_errors: total_errors.max(groups.len()),
        workspace_frames,
        groups,
    }
}

/// Builds a high-context AI prompt for fixing a grouped production error, attaching snippets from workspace frames.
pub fn build_ai_log_fix_prompt(group: &ErrorGroup) -> String {
    let mut code_ctx = String::new();
    for f in group.frames.iter().filter(|f| f.in_workspace).take(3) {
        if let Some(path) = &f.resolved_path
            && let Ok(content) = fs::read_to_string(path)
        {
            let lines: Vec<&str> = content.lines().collect();
            let start = f.line.saturating_sub(6);
            let end = (f.line + 5).min(lines.len());
            let label = f.rel_path.as_deref().unwrap_or(&f.file_hint);
            let _ = writeln!(code_ctx, "\n### {label}:{}\n```", f.line);
            for (idx, l) in lines[start..end].iter().enumerate() {
                let lno = start + idx + 1;
                let marker = if lno == f.line { ">>>" } else { "   " };
                let _ = writeln!(code_ctx, "{marker} {lno:>4} | {l}");
            }
            code_ctx.push_str("```\n");
        }
    }
    format!(
        "Analise este erro capturado nos logs ({}, {} ocorrência(s)):\n\n```\n{}\n```\n\
         Trechos do meu código no stacktrace:{code_ctx}\n\
         Explique a causa raiz objetivamente em português e proponha a correção exata do código.",
        group.severity.label(),
        group.count,
        group.raw_excerpt
    )
}

fn detect_error_severity(line: &str) -> Option<LogSeverity> {
    let up = line.to_ascii_uppercase();
    if up.contains("FATAL") || up.contains("PANICKED AT") || up.contains("OUTOFMEMORYERROR") {
        return Some(LogSeverity::Fatal);
    }
    if up.contains("ERROR")
        || up.contains("EXCEPTION")
        || up.contains("CAUSED BY:")
        || up.contains("TRACEBACK")
        || up.contains("500 INTERNAL SERVER ERROR")
        || up.contains("502 BAD GATEWAY")
        || up.contains("503 SERVICE UNAVAILABLE")
        || up.contains("TYPEERROR:")
        || up.contains("REFERENCEERROR:")
        || up.contains("VALUEERROR:")
        || up.contains("KEYERROR:")
        || up.contains("ATTRIBUTEERROR:")
        || up.contains("NULLPOINTEREXCEPTION")
    {
        return Some(LogSeverity::Error);
    }
    if up.contains(" WARN ") || up.starts_with("WARN") || up.contains("[WARN]") {
        return Some(LogSeverity::Warn);
    }
    None
}

fn normalize_signature(line: &str, p: &FramePatterns) -> String {
    let s1 = p.timestamp.replace_all(line, "<ts>");
    let s2 = p.uuid.replace_all(&s1, "<uuid>");
    let s3 = p.hex.replace_all(&s2, "<hex>");
    let s4 = p.numbers.replace_all(&s3, "<n>");
    s4.trim().chars().take(140).collect()
}

fn extract_stack_frame(
    line: &str,
    p: &FramePatterns,
    workspace_root: Option<&Path>,
    ws_index: Option<&WorkspaceFileIndex>,
) -> Option<StackFrameHit> {
    let (file_hint, line_no) = if let Some(cap) = p.python.captures(line) {
        (cap[1].to_owned(), cap[2].parse().ok()?)
    } else if let Some(cap) = p.csharp.captures(line) {
        (cap[1].to_owned(), cap[2].parse().ok()?)
    } else if let Some(cap) = p.php.captures(line) {
        (cap[1].to_owned(), cap[2].parse().ok()?)
    } else if let Some(cap) = p.java.captures(line) {
        (cap[1].to_owned(), cap[2].parse().ok()?)
    } else {
        let cap = p.generic_colon.captures(line)?;
        (cap[1].to_owned(), cap[2].parse().ok()?)
    };

    let (resolved_path, rel_path) =
        resolve_workspace_file(&file_hint, workspace_root, ws_index);
    let in_workspace = resolved_path.is_some();

    Some(StackFrameHit {
        raw_line: line.to_owned(),
        file_hint,
        line: line_no,
        resolved_path,
        rel_path,
        in_workspace,
    })
}

struct WorkspaceFileIndex {
    by_rel: HashMap<String, PathBuf>,
    by_name: HashMap<String, Vec<PathBuf>>,
}

fn build_workspace_file_index(root: &Path) -> WorkspaceFileIndex {
    let mut index = WorkspaceFileIndex {
        by_rel: HashMap::new(),
        by_name: HashMap::new(),
    };
    let mut visited = 0usize;
    walk_index(root, root, &mut index, &mut visited, 0);
    index
}

fn walk_index(
    root: &Path,
    dir: &Path,
    index: &mut WorkspaceFileIndex,
    visited: &mut usize,
    depth: usize,
) {
    if depth > 8 || *visited > 4_000 {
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
            walk_index(root, &path, index, visited, depth + 1);
        } else {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            index.by_rel.insert(rel.to_ascii_lowercase(), path.clone());
            index
                .by_name
                .entry(name.to_ascii_lowercase())
                .or_default()
                .push(path);
        }
    }
}

fn resolve_workspace_file(
    hint: &str,
    workspace_root: Option<&Path>,
    ws_index: Option<&WorkspaceFileIndex>,
) -> (Option<PathBuf>, Option<String>) {
    let Some(root) = workspace_root else {
        return (None, None);
    };
    let normalized = hint.replace('\\', "/");
    let direct = Path::new(hint);
    if direct.is_absolute()
        && direct.is_file()
        && let Ok(rel) = direct.strip_prefix(root)
    {
        return (
            Some(direct.to_path_buf()),
            Some(rel.to_string_lossy().replace('\\', "/")),
        );
    }
    let joined = root.join(normalized.trim_start_matches("./"));
    if joined.is_file() {
        let rel = joined
            .strip_prefix(root)
            .unwrap_or(&joined)
            .to_string_lossy()
            .replace('\\', "/");
        return (Some(joined), Some(rel));
    }
    if let Some(index) = ws_index {
        let low = normalized.trim_start_matches("./").to_ascii_lowercase();
        if let Some(p) = index.by_rel.get(&low) {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            return (Some(p.clone()), Some(rel));
        }
        // Suffix match (handles container paths like `/app/src/orders.py` -> `src/orders.py`)
        for (rel_low, p) in &index.by_rel {
            if low.ends_with(rel_low) {
                let rel = p
                    .strip_prefix(root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/");
                return (Some(p.clone()), Some(rel));
            }
        }
        // Basename match (handles Java `UserController.java:42`)
        if let Some(fname) = normalized.rsplit('/').next()
            && let Some(cands) = index.by_name.get(&fname.to_ascii_lowercase())
            && let Some(first) = cands.first()
        {
            let rel = first
                .strip_prefix(root)
                .unwrap_or(first)
                .to_string_lossy()
                .replace('\\', "/");
            return (Some(first.clone()), Some(rel));
        }
    }
    (None, None)
}
