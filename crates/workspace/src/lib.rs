use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use thiserror::Error;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "build",
    "dist",
    "out",
    ".gradle",
    ".intellijPlatform",
    ".idea",
    ".vscode",
    ".venv",
    "__pycache__",
];

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("Erro de I/O no workspace: {0}")]
    Io(#[from] std::io::Error),
    #[error("Caminho fora do diretório raiz do workspace: {0}")]
    OutsideWorkspace(String),
    #[error("Workspace inválido ou inexistente: {0}")]
    InvalidRoot(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

impl FileStamp {
    pub fn capture(path: &Path) -> Result<Self, WorkspaceError> {
        let meta = fs::metadata(path)?;
        Ok(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }

    pub fn has_external_change(&self, path: &Path) -> bool {
        let Ok(current) = Self::capture(path) else {
            return true;
        };
        current.len != self.len || current.modified != self.modified
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub name: String,
    pub relative_path: PathBuf,
    pub full_path: PathBuf,
    pub is_dir: bool,
    pub depth: usize,
    pub expanded: bool,
}

#[derive(Debug, Clone)]
pub struct LazyFileTree {
    root: PathBuf,
    expanded_dirs: HashSet<PathBuf>,
    children_cache: HashMap<PathBuf, Vec<DirChild>>,
}

#[derive(Debug, Clone)]
struct DirChild {
    name: String,
    relative_path: PathBuf,
    full_path: PathBuf,
    is_dir: bool,
}

impl LazyFileTree {
    pub fn open(root: PathBuf) -> Result<Self, WorkspaceError> {
        if !root.is_dir() {
            return Err(WorkspaceError::InvalidRoot(root.display().to_string()));
        }
        let canonical = fs::canonicalize(&root).unwrap_or(root);
        let mut tree = Self {
            root: canonical,
            expanded_dirs: HashSet::new(),
            children_cache: HashMap::new(),
        };
        let root_rel = PathBuf::new();
        tree.expanded_dirs.insert(root_rel.clone());
        tree.load_dir_children(&root_rel)?;
        Ok(tree)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn toggle_dir(&mut self, relative_dir: &Path) -> Result<bool, WorkspaceError> {
        if self.expanded_dirs.contains(relative_dir) {
            self.expanded_dirs.remove(relative_dir);
            return Ok(false);
        }
        if !self.children_cache.contains_key(relative_dir) {
            self.load_dir_children(relative_dir)?;
        }
        self.expanded_dirs.insert(relative_dir.to_path_buf());
        Ok(true)
    }

    pub fn refresh(&mut self) -> Result<(), WorkspaceError> {
        let dirs: Vec<PathBuf> = self.expanded_dirs.iter().cloned().collect();
        self.children_cache.clear();
        for dir in dirs {
            let _ = self.load_dir_children(&dir);
        }
        if !self.children_cache.contains_key(&PathBuf::new()) {
            self.load_dir_children(&PathBuf::new())?;
        }
        Ok(())
    }

    pub fn visible_entries(&self) -> Vec<TreeEntry> {
        let mut out = Vec::new();
        self.collect_visible(&PathBuf::new(), 0, &mut out);
        out
    }

    fn collect_visible(&self, rel_dir: &Path, depth: usize, out: &mut Vec<TreeEntry>) {
        let Some(children) = self.children_cache.get(rel_dir) else {
            return;
        };
        for child in children {
            let expanded = child.is_dir && self.expanded_dirs.contains(&child.relative_path);
            out.push(TreeEntry {
                name: child.name.clone(),
                relative_path: child.relative_path.clone(),
                full_path: child.full_path.clone(),
                is_dir: child.is_dir,
                depth,
                expanded,
            });
            if expanded {
                self.collect_visible(&child.relative_path, depth + 1, out);
            }
        }
    }

    fn load_dir_children(&mut self, rel_dir: &Path) -> Result<(), WorkspaceError> {
        let abs_dir = if rel_dir.as_os_str().is_empty() {
            self.root.clone()
        } else {
            safe_resolve(&self.root, rel_dir)?
        };
        let mut items = Vec::new();
        for entry in fs::read_dir(&abs_dir)? {
            let Ok(entry) = entry else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let is_dir = file_type.is_dir();
            if is_dir && is_ignored_dir_name(&name) {
                continue;
            }
            let relative_path = if rel_dir.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                rel_dir.join(&name)
            };
            items.push(DirChild {
                name,
                relative_path,
                full_path: entry.path(),
                is_dir,
            });
        }
        items.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
        });
        self.children_cache.insert(rel_dir.to_path_buf(), items);
        Ok(())
    }
}

pub fn is_ignored_dir_name(name: &str) -> bool {
    IGNORED_DIRS
        .iter()
        .any(|ignored| ignored.eq_ignore_ascii_case(name))
}

pub fn safe_resolve(workspace_root: &Path, candidate: &Path) -> Result<PathBuf, WorkspaceError> {
    let canonical_root =
        fs::canonicalize(workspace_root).unwrap_or_else(|_| normalize_lexical(workspace_root));
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        canonical_root.join(candidate)
    };

    let resolved = if joined.exists() {
        fs::canonicalize(&joined).unwrap_or_else(|_| normalize_lexical(&joined))
    } else {
        normalize_lexical(&joined)
    };

    if !resolved.starts_with(&canonical_root) {
        return Err(WorkspaceError::OutsideWorkspace(
            candidate.display().to_string(),
        ));
    }
    Ok(resolved)
}

pub fn is_sensitive_relative_path(relative_path: &str) -> bool {
    let norm = relative_path
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    if norm.is_empty() || norm == ".git/config" || norm.starts_with(".git/") {
        return true;
    }
    let file_name = norm.rsplit('/').next().unwrap_or("");
    if file_name == ".env"
        || file_name.starts_with(".env.")
        || matches!(
            file_name,
            "id_rsa"
                | "id_ed25519"
                | "id_ecdsa"
                | ".npmrc"
                | ".pypirc"
                | ".netrc"
                | "credentials.json"
                | "secrets.json"
                | "secrets.yml"
                | "secrets.yaml"
        )
    {
        return true;
    }
    if [".pem", ".key", ".p12", ".pfx", ".jks", ".kdbx", ".tfstate"]
        .iter()
        .any(|ext| file_name.ends_with(ext))
    {
        return true;
    }
    file_name.contains("secret") || file_name.contains("credential")
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_tree_expands_only_requested_directories_and_skips_ignored() {
        let root = std::env::temp_dir().join(format!("creatingj-ws-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src/nested")).expect("mkdir src");
        fs::create_dir_all(root.join("target/debug")).expect("mkdir target");
        fs::write(root.join("src/main.rs"), "fn main() {}").expect("write main");
        fs::write(root.join("src/nested/mod.rs"), "// mod").expect("write mod");
        fs::write(root.join("README.md"), "# test").expect("write readme");

        let mut tree = LazyFileTree::open(root.clone()).expect("open tree");
        let top = tree.visible_entries();
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].name, "src");
        assert!(top[0].is_dir);
        assert_eq!(top[1].name, "README.md");

        assert!(tree.toggle_dir(Path::new("src")).expect("expand src"));
        let expanded = tree.visible_entries();
        assert_eq!(expanded.len(), 4);
        assert_eq!(expanded[1].name, "nested");
        assert_eq!(expanded[2].name, "main.rs");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn blocks_traversal_outside_workspace_and_detects_external_file_changes() {
        let root = std::env::temp_dir().join(format!("creatingj-ws-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("mkdir");
        let file = root.join("app.rs");
        fs::write(&file, "v1").expect("write v1");

        assert!(safe_resolve(&root, Path::new("app.rs")).is_ok());
        assert!(safe_resolve(&root, Path::new("../outside.txt")).is_err());
        assert!(is_sensitive_relative_path(".env.local"));
        assert!(is_sensitive_relative_path("certs/prod.pem"));
        assert!(!is_sensitive_relative_path("src/main.rs"));

        let stamp = FileStamp::capture(&file).expect("stamp");
        assert!(!stamp.has_external_change(&file));
        fs::write(&file, "v2 modified externally").expect("write v2");
        assert!(stamp.has_external_change(&file));

        let _ = fs::remove_dir_all(&root);
    }
}
