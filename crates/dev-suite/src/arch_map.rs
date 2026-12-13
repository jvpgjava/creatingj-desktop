use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ArchNode {
    pub id: usize,
    pub label: String,
    pub rel_path: String,
    pub full_path: PathBuf,
    pub group: String,
    pub language: String,
    pub in_degree: usize,
    pub out_degree: usize,
    pub in_cycle: bool,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct ArchEdge {
    pub from: usize,
    pub to: usize,
    pub is_cycle: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ArchitectureMap {
    pub nodes: Vec<ArchNode>,
    pub edges: Vec<ArchEdge>,
    pub cycles: Vec<Vec<String>>,
    pub external_libs: Vec<(String, usize)>,
    pub groups: Vec<String>,
}

struct ImportPatterns {
    js_from: Regex,
    js_require: Regex,
    py_from: Regex,
    py_import: Regex,
    java_import: Regex,
    rust_use: Regex,
    rust_mod: Regex,
    go_import: Regex,
    csharp_using: Regex,
    php_use: Regex,
    c_include: Regex,
    ruby_req: Regex,
    elixir_mod: Regex,
    dart_import: Regex,
}

impl ImportPatterns {
    fn compile() -> Self {
        Self {
            js_from: Regex::new(r#"(?:import|export)\s+[^'"]*?\bfrom\s+['"]([^'"]+)['"]"#)
                .expect("re"),
            js_require: Regex::new(r#"(?:require|import)\s*\(\s*['"]([^'"]+)['"]\s*\)"#)
                .expect("re"),
            py_from: Regex::new(r"^\s*from\s+([A-Za-z0-9_.]+)\s+import\b").expect("re"),
            py_import: Regex::new(r"^\s*import\s+([A-Za-z0-9_.]+)").expect("re"),
            java_import: Regex::new(r"^\s*import\s+(?:static\s+)?([A-Za-z0-9_.]+)").expect("re"),
            rust_use: Regex::new(r"^\s*(?:pub\s+)?use\s+([A-Za-z0-9_:]+)").expect("re"),
            rust_mod: Regex::new(r"^\s*(?:pub\s+)?mod\s+([A-Za-z0-9_]+)\s*;").expect("re"),
            go_import: Regex::new(r#"^\s*(?:[A-Za-z0-9_.]+\s+)?"([^"]+)""#).expect("re"),
            csharp_using: Regex::new(r"^\s*using\s+(?:static\s+)?([A-Za-z0-9_.]+)\s*;")
                .expect("re"),
            php_use: Regex::new(r"^\s*use\s+([A-Za-z0-9_\\]+)").expect("re"),
            c_include: Regex::new(r#"^\s*#include\s+["<]([^">]+)[">]"#).expect("re"),
            ruby_req: Regex::new(r#"^\s*require(?:_relative)?\s+['"]([^'"]+)['"]"#).expect("re"),
            elixir_mod: Regex::new(r"^\s*(?:alias|import|use)\s+([A-Za-z0-9_.]+)").expect("re"),
            dart_import: Regex::new(r#"^\s*(?:import|export|part)\s+['"]([^'"]+)['"]"#)
                .expect("re"),
        }
    }
}

struct ScannedFile {
    full_path: PathBuf,
    rel_path: String,
    ext: String,
    group: String,
    imports: Vec<String>,
}

/// Scans any workspace (all major languages & frameworks), builds the module dependency graph,
/// detects circular dependencies via Tarjan SCC, and computes a clean static 2D clustered layout.
#[allow(clippy::too_many_lines)]
pub fn analyze_workspace_architecture(root: &Path) -> ArchitectureMap {
    let patterns = ImportPatterns::compile();
    let mut files = Vec::new();
    let mut visited = 0usize;
    collect_arch_files(root, root, &patterns, &mut files, &mut visited, 0);
    if files.is_empty() {
        return ArchitectureMap::default();
    }

    // Build fast lookup indexes so ANY language's import style resolves accurately
    let mut rel_exact: HashMap<String, usize> = HashMap::new();
    let mut rel_no_ext: HashMap<String, usize> = HashMap::new();
    let mut stem_index: HashMap<String, Vec<usize>> = HashMap::new();

    for (idx, f) in files.iter().enumerate() {
        let low = f.rel_path.to_ascii_lowercase();
        rel_exact.insert(low.clone(), idx);
        let no_ext = strip_extension(&low).to_owned();
        rel_no_ext.insert(no_ext.clone(), idx);
        if let Some(dir_idx) = no_ext.strip_suffix("/index") {
            rel_no_ext.insert(dir_idx.to_owned(), idx);
        }
        if let Some(dir_mod) = no_ext.strip_suffix("/mod") {
            rel_no_ext.insert(dir_mod.to_owned(), idx);
        }
        if let Some(dir_init) = no_ext.strip_suffix("/__init__") {
            rel_no_ext.insert(dir_init.to_owned(), idx);
        }
        if let Some(stem) = Path::new(&f.rel_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            && !matches!(stem.as_str(), "index" | "mod" | "lib" | "main" | "__init__")
        {
            stem_index.entry(stem).or_default().push(idx);
        }
    }

    let mut edge_set: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut ext_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut in_deg = vec![0usize; files.len()];
    let mut out_deg = vec![0usize; files.len()];

    for (from_idx, f) in files.iter().enumerate() {
        for raw_imp in &f.imports {
            if let Some(to_idx) = resolve_import_target(
                from_idx,
                f,
                raw_imp,
                &rel_exact,
                &rel_no_ext,
                &stem_index,
            ) {
                if to_idx != from_idx && edge_set.insert((from_idx, to_idx)) {
                    out_deg[from_idx] += 1;
                    in_deg[to_idx] += 1;
                }
            } else if let Some(pkg) = normalize_external_package(raw_imp, &f.ext) {
                *ext_counts.entry(pkg).or_insert(0) += 1;
            }
        }
    }

    // Build adjacency list & run Tarjan's SCC to detect ALL circular dependencies
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); files.len()];
    for &(u, v) in &edge_set {
        adj[u].push(v);
    }
    let sccs = tarjan_scc(files.len(), &adj);
    let mut in_cycle = vec![false; files.len()];
    let mut cycles = Vec::new();
    for comp in sccs {
        if comp.len() > 1 {
            let mut names = Vec::with_capacity(comp.len());
            for &id in &comp {
                in_cycle[id] = true;
                names.push(files[id].rel_path.clone());
            }
            names.sort();
            cycles.push(names);
        }
    }

    let edges: Vec<ArchEdge> = edge_set
        .into_iter()
        .map(|(from, to)| ArchEdge {
            from,
            to,
            is_cycle: in_cycle[from] && in_cycle[to],
        })
        .collect();

    let mut group_set = BTreeSet::new();
    for f in &files {
        group_set.insert(f.group.clone());
    }
    let groups: Vec<String> = group_set.into_iter().collect();

    let mut nodes: Vec<ArchNode> = files
        .into_iter()
        .enumerate()
        .map(|(id, f)| {
            let label = Path::new(&f.rel_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&f.rel_path)
                .to_owned();
            ArchNode {
                id,
                label,
                rel_path: f.rel_path,
                full_path: f.full_path,
                group: f.group,
                language: f.ext.to_ascii_uppercase(),
                in_degree: in_deg[id],
                out_degree: out_deg[id],
                in_cycle: in_cycle[id],
                x: 0.0,
                y: 0.0,
            }
        })
        .collect();

    compute_clustered_layout(&mut nodes, &groups);

    let mut external_libs: Vec<(String, usize)> = ext_counts.into_iter().collect();
    external_libs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    external_libs.truncate(30);

    ArchitectureMap {
        nodes,
        edges,
        cycles,
        external_libs,
        groups,
    }
}

#[allow(clippy::too_many_lines)]
fn collect_arch_files(
    root: &Path,
    dir: &Path,
    p: &ImportPatterns,
    out: &mut Vec<ScannedFile>,
    visited: &mut usize,
    depth: usize,
) {
    if depth > 7 || *visited > 3_500 || out.len() >= 180 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);

    for entry in entries {
        *visited += 1;
        if *visited > 3_500 || out.len() >= 180 {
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
                    | ".next"
                    | ".nuxt"
                    | ".angular"
                    | "vendor"
                    | "bin"
                    | "obj"
                    | "out"
                    | "migrations"
            ) {
                continue;
            }
            collect_arch_files(root, &path, p, out, visited, depth + 1);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "ts" | "tsx"
                | "js"
                | "jsx"
                | "mjs"
                | "cjs"
                | "vue"
                | "svelte"
                | "astro"
                | "py"
                | "java"
                | "kt"
                | "scala"
                | "rs"
                | "go"
                | "cs"
                | "php"
                | "c"
                | "cpp"
                | "cc"
                | "h"
                | "hpp"
                | "rb"
                | "ex"
                | "exs"
                | "dart"
                | "swift"
                | "zig"
                | "lua"
        ) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 200 * 1024 {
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
        let group = derive_group(&rel);
        let imports = extract_imports_universal(&ext, &raw, p);
        out.push(ScannedFile {
            full_path: path,
            rel_path: rel,
            ext,
            group,
            imports,
        });
    }
}

fn extract_imports_universal(ext: &str, raw: &str, p: &ImportPatterns) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_go_import_block = false;
    for line in raw.lines().take(250) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') && ext != "c" && ext != "cpp" && ext != "h" && ext != "hpp" && ext != "cc" {
            continue;
        }
        match ext {
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" | "astro" => {
                for cap in p.js_from.captures_iter(line) {
                    out.push(cap[1].to_owned());
                }
                for cap in p.js_require.captures_iter(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "py" => {
                if let Some(cap) = p.py_from.captures(line) {
                    out.push(cap[1].to_owned());
                } else if let Some(cap) = p.py_import.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "java" | "kt" | "scala" => {
                if let Some(cap) = p.java_import.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "rs" => {
                if let Some(cap) = p.rust_use.captures(line) {
                    out.push(cap[1].to_owned());
                } else if let Some(cap) = p.rust_mod.captures(line) {
                    out.push(format!("./{}", &cap[1]));
                }
            }
            "go" => {
                if trimmed.starts_with("import (") {
                    in_go_import_block = true;
                } else if in_go_import_block && trimmed.starts_with(')') {
                    in_go_import_block = false;
                } else if (in_go_import_block || trimmed.starts_with("import "))
                    && let Some(cap) = p.go_import.captures(line)
                {
                    out.push(cap[1].to_owned());
                }
            }
            "cs" => {
                if let Some(cap) = p.csharp_using.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "php" => {
                if let Some(cap) = p.php_use.captures(line) {
                    out.push(cap[1].replace('\\', "/"));
                }
            }
            "c" | "cpp" | "cc" | "h" | "hpp" => {
                if let Some(cap) = p.c_include.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "rb" => {
                if let Some(cap) = p.ruby_req.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "ex" | "exs" => {
                if let Some(cap) = p.elixir_mod.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            "dart" => {
                if let Some(cap) = p.dart_import.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
            _ => {
                if let Some(cap) = p.js_require.captures(line) {
                    out.push(cap[1].to_owned());
                } else if let Some(cap) = p.py_import.captures(line) {
                    out.push(cap[1].to_owned());
                }
            }
        }
    }
    out
}

fn resolve_import_target(
    from_idx: usize,
    from: &ScannedFile,
    raw_imp: &str,
    rel_exact: &HashMap<String, usize>,
    rel_no_ext: &HashMap<String, usize>,
    stem_index: &HashMap<String, Vec<usize>>,
) -> Option<usize> {
    let imp = raw_imp.trim();
    if imp.is_empty() {
        return None;
    }

    // 1. Relative path (`./foo`, `../bar`, Python `.mod`)
    if imp.starts_with("./") || imp.starts_with("../") {
        let base_dir = Path::new(&from.rel_path)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        let joined = normalize_rel_join(base_dir, imp).to_ascii_lowercase();
        if let Some(&idx) = rel_exact.get(&joined) {
            return Some(idx);
        }
        let no_ext = strip_extension(&joined).to_owned();
        if let Some(&idx) = rel_no_ext.get(&no_ext) {
            return Some(idx);
        }
    }

    // 2. Rust `crate::foo::bar` or workspace crate `creatingj_foo`
    if let Some(rest) = imp.strip_prefix("crate::").or_else(|| imp.strip_prefix("super::")) {
        let seg = rest.split("::").next().unwrap_or("").to_ascii_lowercase();
        if let Some(cands) = stem_index.get(&seg)
            && let Some(&same_grp) = cands.iter().find(|&&i| i != from_idx)
        {
            return Some(same_grp);
        }
    }

    // 3. Slash/dot path suffix match (covers TS path aliases, Python packages, Java/C#/PHP/Go/Dart)
    let slash_path = imp
        .trim_start_matches("@/")
        .trim_start_matches("~/")
        .trim_start_matches('.')
        .replace("::", "/")
        .replace('.', "/")
        .to_ascii_lowercase();
    let slash_no_ext = strip_extension(&slash_path).to_owned();
    if let Some(&idx) = rel_no_ext.get(&slash_no_ext) {
        return Some(idx);
    }
    if slash_no_ext.len() >= 4 {
        for (k, &idx) in rel_no_ext {
            if idx != from_idx
                && (k.ends_with(&format!("/{slash_no_ext}")) || k == &slash_no_ext)
            {
                return Some(idx);
            }
        }
    }

    // 4. Final segment stem match (only when unique in workspace, avoids noisy false positives)
    let last_seg = slash_no_ext.rsplit('/').next().unwrap_or("");
    if last_seg.len() >= 4
        && let Some(cands) = stem_index.get(last_seg)
        && cands.len() == 1
        && cands[0] != from_idx
    {
        return Some(cands[0]);
    }
    None
}

fn normalize_rel_join(base: &Path, rel: &str) -> String {
    let mut parts: Vec<String> = base
        .to_string_lossy()
        .replace('\\', "/")
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for seg in rel.replace('\\', "/").split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                let _ = parts.pop();
            }
            other => parts.push(other.to_owned()),
        }
    }
    parts.join("/")
}

fn strip_extension(path: &str) -> &str {
    let fname = path.rsplit('/').next().unwrap_or(path);
    if let Some(dot) = fname.rfind('.') {
        &path[..path.len() - (fname.len() - dot)]
    } else {
        path
    }
}

fn derive_group(rel: &str) -> String {
    let mut segs = rel.split('/').filter(|s| !s.is_empty());
    let first = segs.next().unwrap_or("root");
    if matches!(first, "src" | "crates" | "packages" | "apps" | "app" | "lib") {
        segs.next().unwrap_or(first).to_owned()
    } else {
        first.to_owned()
    }
}

fn normalize_external_package(raw_imp: &str, ext: &str) -> Option<String> {
    let imp = raw_imp.trim();
    if imp.is_empty()
        || imp.starts_with('.')
        || imp.starts_with("crate::")
        || imp.starts_with("super::")
        || imp.starts_with("self::")
    {
        return None;
    }
    if ext == "rs" {
        let root = imp.split("::").next()?;
        if matches!(root, "std" | "core" | "alloc") {
            return None;
        }
        return Some(root.to_owned());
    }
    if imp.starts_with('@') {
        let parts: Vec<&str> = imp.split('/').take(2).collect();
        return Some(parts.join("/"));
    }
    let root = imp.split(['/', '.', ':']).next()?;
    if root.len() < 2 {
        return None;
    }
    Some(root.to_owned())
}

fn tarjan_scc(n: usize, adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct State<'a> {
        adj: &'a [Vec<usize>],
        index: usize,
        indices: Vec<Option<usize>>,
        lowlink: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        sccs: Vec<Vec<usize>>,
    }

    fn strongconnect(v: usize, st: &mut State<'_>) {
        st.indices[v] = Some(st.index);
        st.lowlink[v] = st.index;
        st.index += 1;
        st.stack.push(v);
        st.on_stack[v] = true;

        for &w in &st.adj[v] {
            if st.indices[w].is_none() {
                strongconnect(w, st);
                st.lowlink[v] = st.lowlink[v].min(st.lowlink[w]);
            } else if st.on_stack[w]
                && let Some(idx_w) = st.indices[w]
            {
                st.lowlink[v] = st.lowlink[v].min(idx_w);
            }
        }

        if Some(st.lowlink[v]) == st.indices[v] {
            let mut comp = Vec::new();
            while let Some(w) = st.stack.pop() {
                st.on_stack[w] = false;
                comp.push(w);
                if w == v {
                    break;
                }
            }
            st.sccs.push(comp);
        }
    }

    let mut st = State {
        adj,
        index: 0,
        indices: vec![None; n],
        lowlink: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for v in 0..n {
        if st.indices[v].is_none() {
            strongconnect(v, &mut st);
        }
    }
    st.sccs
}

fn compute_clustered_layout(nodes: &mut [ArchNode], groups: &[String]) {
    let g_count = groups.len().max(1);
    let mut by_group: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for n in nodes.iter() {
        by_group.entry(n.group.clone()).or_default().push(n.id);
    }

    let outer_r = if g_count == 1 {
        0.0
    } else {
        (210.0 + (g_count as f32) * 28.0).min(460.0)
    };

    for (gi, grp_name) in groups.iter().enumerate() {
        let angle = (gi as f32) * TAU / (g_count as f32);
        let cx = outer_r * angle.cos();
        let cy = outer_r * angle.sin();
        let Some(ids) = by_group.get(grp_name.as_str()) else {
            continue;
        };
        let count = ids.len();
        let inner_r = if count <= 1 {
            0.0
        } else {
            (62.0 + (count as f32) * 11.0).min(210.0)
        };
        for (i, &id) in ids.iter().enumerate() {
            let a = (i as f32) * TAU / (count.max(1) as f32);
            let ring_scale = if count > 14 && i % 2 == 1 { 0.62 } else { 1.0 };
            nodes[id].x = cx + inner_r * ring_scale * a.cos();
            nodes[id].y = cy + inner_r * ring_scale * a.sin();
        }
    }
}
