use creatingj_workspace::safe_resolve;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

const MAX_DIFF_BYTES: usize = 256 * 1024;
const LINEAGE_FILENAME: &str = "creatingj-branch-lineage.json";

#[derive(Debug, Error)]
pub enum GitError {
    #[error("Erro ao executar git: {0}")]
    Io(#[from] std::io::Error),
    #[error("Comando git falhou: {0}")]
    CommandFailed(String),
    #[error("Caminho fora do repositório: {0}")]
    InvalidPath(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileStatus {
    pub index_code: char,
    pub worktree_code: char,
    pub relative_path: PathBuf,
}

impl GitFileStatus {
    pub fn is_staged(&self) -> bool {
        self.index_code != ' ' && self.index_code != '?'
    }

    pub fn is_untracked(&self) -> bool {
        self.index_code == '?' && self.worktree_code == '?'
    }

    pub fn badge(&self) -> String {
        format!("{}{}", self.index_code, self.worktree_code)
            .trim()
            .to_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchOriginSource {
    ExactRecorded,
    ReflogDetected,
    MergeBaseInferred,
    RootBranch,
}

impl BranchOriginSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::ExactRecorded => "exato (CreatingJ)",
            Self::ReflogDetected => "reflog Git",
            Self::MergeBaseInferred => "ancestral Git",
            Self::RootBranch => "branch raiz",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchOriginInfo {
    pub branch: String,
    pub parent_branch: Option<String>,
    pub source: BranchOriginSource,
    pub lineage_chain: Vec<String>,
    pub ahead: usize,
    pub behind: usize,
    pub base_commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitItem {
    pub short_hash: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSummary {
    pub branch: String,
    pub origin: BranchOriginInfo,
    pub branches: Vec<String>,
    pub files: Vec<GitFileStatus>,
    pub recent_commits: Vec<GitCommitItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct LineageRecord {
    parent_branch: String,
    base_commit: String,
    created_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct LineageStore {
    branches: BTreeMap<String, LineageRecord>,
}

pub fn load_summary(root: &Path) -> Result<GitSummary, GitError> {
    let branch = current_branch(root)?;
    let branches = list_local_branches(root).unwrap_or_default();
    let files = status(root)?;
    let origin = resolve_branch_origin(root, &branch, &branches);
    let recent_commits = recent_log(root, 12).unwrap_or_default();
    Ok(GitSummary {
        branch,
        origin,
        branches,
        files,
        recent_commits,
    })
}

pub fn current_branch(root: &Path) -> Result<String, GitError> {
    let out = run_git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let trimmed = out.trim();
    if trimmed.is_empty() {
        Ok("HEAD".to_owned())
    } else {
        Ok(trimmed.to_owned())
    }
}

pub fn list_local_branches(root: &Path) -> Result<Vec<String>, GitError> {
    let out = run_git(root, &["for-each-ref", "--format=%(refname:short)", "refs/heads"])?;
    Ok(out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

pub fn create_branch_from_current(root: &Path, new_branch: &str) -> Result<BranchOriginInfo, GitError> {
    let trimmed = new_branch.trim();
    if trimmed.is_empty() || trimmed.contains(' ') || trimmed.starts_with('-') {
        return Err(GitError::CommandFailed(
            "Nome de branch inválido (sem espaços e não pode começar com '-').".to_owned(),
        ));
    }
    let parent = current_branch(root)?;
    let base_commit = run_git(root, &["rev-parse", "--short", "HEAD"])
        .map_or_default(|s| s.trim().to_owned());

    let _ = run_git(root, &["checkout", "-b", trimmed])?;
    record_branch_origin(root, trimmed, &parent, &base_commit);

    let branches = list_local_branches(root).unwrap_or_default();
    Ok(resolve_branch_origin(root, trimmed, &branches))
}

pub fn checkout_branch(root: &Path, branch: &str) -> Result<(), GitError> {
    let trimmed = branch.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return Err(GitError::CommandFailed("Branch inválida.".to_owned()));
    }
    let _ = run_git(root, &["checkout", trimmed])?;
    Ok(())
}

pub fn stage_all(root: &Path) -> Result<(), GitError> {
    let _ = run_git(root, &["add", "-A"])?;
    Ok(())
}

pub fn commit(root: &Path, message: &str) -> Result<String, GitError> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(GitError::CommandFailed(
            "Informe uma mensagem de commit.".to_owned(),
        ));
    }
    run_git(root, &["commit", "-m", trimmed])
}

pub fn pull(root: &Path) -> Result<String, GitError> {
    run_git(root, &["pull", "--ff-only"])
}

pub fn push(root: &Path) -> Result<String, GitError> {
    let branch = current_branch(root)?;
    if let Ok(out) = run_git(root, &["push"]) {
        Ok(out)
    } else {
        run_git(root, &["push", "-u", "origin", &branch])
    }
}

pub fn fetch(root: &Path) -> Result<String, GitError> {
    run_git(root, &["fetch", "--all", "--prune"])
}

pub fn recent_log(root: &Path, limit: usize) -> Result<Vec<GitCommitItem>, GitError> {
    let max_arg = format!("-n{}", limit.clamp(1, 50));
    let out = run_git(
        root,
        &[
            "log",
            &max_arg,
            "--pretty=format:%h%x1f%an%x1f%ar%x1f%s",
        ],
    )?;
    let mut items = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.split('\x1f').collect();
        if parts.len() >= 4 {
            items.push(GitCommitItem {
                short_hash: parts[0].to_owned(),
                author: parts[1].to_owned(),
                date: parts[2].to_owned(),
                subject: parts[3].to_owned(),
            });
        }
    }
    Ok(items)
}

pub fn resolve_branch_origin(
    root: &Path,
    branch: &str,
    local_branches: &[String],
) -> BranchOriginInfo {
    let store = load_lineage_store(root);
    let (parent_branch, source, base_commit) =
        detect_direct_parent(root, branch, local_branches, &store);

    let (ahead, behind) = if let Some(parent) = &parent_branch {
        ahead_behind(root, branch, parent)
    } else {
        (0, 0)
    };

    let mut chain = vec![branch.to_owned()];
    let mut cursor = parent_branch.clone();
    let mut guard = 0usize;
    while let Some(p) = cursor {
        if guard >= 8 || chain.contains(&p) {
            break;
        }
        chain.push(p.clone());
        let (next_p, _, _) = detect_direct_parent(root, &p, local_branches, &store);
        cursor = next_p;
        guard += 1;
    }
    chain.reverse();

    BranchOriginInfo {
        branch: branch.to_owned(),
        parent_branch,
        source,
        lineage_chain: chain,
        ahead,
        behind,
        base_commit,
    }
}

fn detect_direct_parent(
    root: &Path,
    branch: &str,
    local_branches: &[String],
    store: &LineageStore,
) -> (Option<String>, BranchOriginSource, Option<String>) {
    if let Some(rec) = store.branches.get(branch)
        && rec.parent_branch != branch
    {
        return (
            Some(rec.parent_branch.clone()),
            BranchOriginSource::ExactRecorded,
            (!rec.base_commit.is_empty()).then(|| rec.base_commit.clone()),
        );
    }

    if is_root_branch_name(branch) {
        return (None, BranchOriginSource::RootBranch, None);
    }

    if let Some(reflog_parent) = detect_parent_from_reflog(root, branch)
        && reflog_parent != branch
    {
        let base = merge_base_short(root, branch, &reflog_parent);
        return (Some(reflog_parent), BranchOriginSource::ReflogDetected, base);
    }

    if let Some((inferred, base)) = infer_parent_from_merge_base(root, branch, local_branches) {
        return (Some(inferred), BranchOriginSource::MergeBaseInferred, base);
    }

    (None, BranchOriginSource::RootBranch, None)
}

fn is_root_branch_name(name: &str) -> bool {
    matches!(name, "main" | "master" | "trunk" | "HEAD")
}

fn detect_parent_from_reflog(root: &Path, branch: &str) -> Option<String> {
    if let Ok(out) = run_git(root, &["reflog", "show", branch, "--format=%gs"]) {
        for line in out.lines().rev() {
            if let Some(rest) = line.strip_prefix("branch: Created from ") {
                let candidate = rest.trim();
                if !candidate.is_empty() && candidate != "HEAD" && candidate != branch {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    if let Ok(out) = run_git(root, &["reflog", "show", "HEAD", "-n", "120", "--format=%gs"]) {
        let suffix = format!(" to {branch}");
        for line in out.lines().rev() {
            if let Some(rest) = line.strip_prefix("checkout: moving from ")
                && let Some(from) = rest.strip_suffix(&suffix)
            {
                let candidate = from.trim();
                if !candidate.is_empty() && candidate != branch && !looks_like_sha(candidate) {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    None
}

fn infer_parent_from_merge_base(
    root: &Path,
    branch: &str,
    local_branches: &[String],
) -> Option<(String, Option<String>)> {
    let mut best: Option<(usize, u8, String, Option<String>)> = None;
    for cand in local_branches {
        if cand == branch {
            continue;
        }
        let Ok(mb) = run_git(root, &["merge-base", branch, cand]) else {
            continue;
        };
        let mb_sha = mb.trim();
        if mb_sha.is_empty() {
            continue;
        }
        let range = format!("{mb_sha}..{branch}");
        let dist = run_git(root, &["rev-list", "--count", &range])
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(usize::MAX);
        let priority = match cand.as_str() {
            "main" | "master" => 0,
            "develop" | "dev" => 1,
            _ => 2,
        };
        let short_base = Some(mb_sha.chars().take(7).collect());
        let is_better = match &best {
            None => true,
            Some((best_dist, best_prio, _, _)) => {
                dist < *best_dist || (dist == *best_dist && priority < *best_prio)
            }
        };
        if is_better {
            best = Some((dist, priority, cand.clone(), short_base));
        }
    }
    best.map(|(_, _, name, base)| (name, base))
}

fn merge_base_short(root: &Path, a: &str, b: &str) -> Option<String> {
    run_git(root, &["merge-base", a, b])
        .ok()
        .map(|s| s.trim().chars().take(7).collect())
        .filter(|s: &String| !s.is_empty())
}

fn ahead_behind(root: &Path, branch: &str, parent: &str) -> (usize, usize) {
    let range = format!("{parent}...{branch}");
    let Ok(out) = run_git(root, &["rev-list", "--left-right", "--count", &range]) else {
        return (0, 0);
    };
    let mut parts = out.split_whitespace();
    let behind = parts
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let ahead = parts
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    (ahead, behind)
}

fn looks_like_sha(s: &str) -> bool {
    s.len() >= 32 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn lineage_file_path(root: &Path) -> Option<PathBuf> {
    let git_dir = run_git(root, &["rev-parse", "--git-dir"]).ok()?;
    let trimmed = git_dir.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = PathBuf::from(trimmed);
    let resolved = if p.is_absolute() { p } else { root.join(p) };
    Some(resolved.join(LINEAGE_FILENAME))
}

fn load_lineage_store(root: &Path) -> LineageStore {
    let Some(path) = lineage_file_path(root) else {
        return LineageStore::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn record_branch_origin(root: &Path, branch: &str, parent: &str, base_commit: &str) {
    let Some(path) = lineage_file_path(root) else {
        return;
    };
    let mut store = load_lineage_store(root);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    store.branches.insert(
        branch.to_owned(),
        LineageRecord {
            parent_branch: parent.to_owned(),
            base_commit: base_commit.to_owned(),
            created_at_unix: now,
        },
    );
    if let Ok(json) = serde_json::to_string_pretty(&store) {
        let _ = fs::write(path, json);
    }
}

pub fn status(root: &Path) -> Result<Vec<GitFileStatus>, GitError> {
    let raw = run_git(root, &["status", "--porcelain=v1", "-z"])?;
    let mut entries = Vec::new();
    let mut parts = raw.split('\0');
    while let Some(item) = parts.next() {
        if item.len() < 4 {
            continue;
        }
        let bytes = item.as_bytes();
        let index_code = bytes[0] as char;
        let worktree_code = bytes[1] as char;
        let path_str = &item[3..];
        if index_code == 'R' || index_code == 'C' {
            let _ = parts.next();
        }
        entries.push(GitFileStatus {
            index_code,
            worktree_code,
            relative_path: PathBuf::from(path_str),
        });
    }
    Ok(entries)
}

pub fn diff_file(root: &Path, relative_path: &Path, staged: bool) -> Result<String, GitError> {
    validate_repo_rel_path(root, relative_path)?;
    let rel = relative_path.to_string_lossy().replace('\\', "/");
    let raw = if staged {
        run_git(root, &["diff", "--cached", "--", &rel])?
    } else {
        run_git(root, &["diff", "--", &rel])?
    };
    if raw.len() <= MAX_DIFF_BYTES {
        Ok(raw)
    } else {
        let mut end = MAX_DIFF_BYTES;
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        Ok(format!("{}\n\n[diff truncado em 256 KB]", &raw[..end]))
    }
}

pub fn stage_file(root: &Path, relative_path: &Path) -> Result<(), GitError> {
    validate_repo_rel_path(root, relative_path)?;
    let rel = relative_path.to_string_lossy().replace('\\', "/");
    let _ = run_git(root, &["add", "--", &rel])?;
    Ok(())
}

pub fn unstage_file(root: &Path, relative_path: &Path) -> Result<(), GitError> {
    validate_repo_rel_path(root, relative_path)?;
    let rel = relative_path.to_string_lossy().replace('\\', "/");
    if run_git(root, &["restore", "--staged", "--", &rel]).is_err() {
        let _ = run_git(root, &["rm", "--cached", "--", &rel])?;
    }
    Ok(())
}

fn validate_repo_rel_path(root: &Path, relative_path: &Path) -> Result<(), GitError> {
    if relative_path.is_absolute() {
        return Err(GitError::InvalidPath(relative_path.display().to_string()));
    }
    safe_resolve(root, relative_path)
        .map_err(|_| GitError::InvalidPath(relative_path.display().to_string()))?;
    Ok(())
}

fn run_git(root: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(GitError::CommandFailed(if stderr.is_empty() {
            format!("git exited with {}", output.status)
        } else {
            stderr
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_temp_repo(suffix: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "creatingj-git-{}-{suffix}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("mkdir");
        assert!(
            Command::new("git")
                .args(["init", "-b", "main"])
                .current_dir(&root)
                .output()
                .expect("git init")
                .status
                .success()
        );
        let _ = Command::new("git")
            .args(["config", "user.email", "test@creatingj.dev"])
            .current_dir(&root)
            .output();
        let _ = Command::new("git")
            .args(["config", "user.name", "CreatingJ Test"])
            .current_dir(&root)
            .output();
        root
    }

    #[test]
    fn lists_status_stages_unstages_and_blocks_traversal_in_real_git_repo() {
        let root = init_temp_repo("status");
        fs::write(root.join("hello.rs"), "fn main() {}\n").expect("write");

        let st = status(&root).expect("status ok");
        assert_eq!(st.len(), 1);
        assert!(st[0].is_untracked());
        assert_eq!(st[0].relative_path, PathBuf::from("hello.rs"));

        assert!(stage_file(&root, Path::new("../outside.rs")).is_err());

        stage_file(&root, Path::new("hello.rs")).expect("stage ok");
        let st_staged = status(&root).expect("status staged");
        assert!(st_staged[0].is_staged());

        let diff = diff_file(&root, Path::new("hello.rs"), true).expect("diff ok");
        assert!(diff.contains("+fn main() {}"));

        unstage_file(&root, Path::new("hello.rs")).expect("unstage ok");
        let st_after = status(&root).expect("status after unstage");
        assert!(st_after[0].is_untracked());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tracks_exact_branch_lineage_chain_and_infers_external_branches() {
        let root = init_temp_repo("lineage");
        fs::write(root.join("a.txt"), "v1\n").expect("write");
        stage_all(&root).expect("stage");
        commit(&root, "init").expect("commit");

        let feat = create_branch_from_current(&root, "feat/auth").expect("create feat/auth");
        assert_eq!(feat.parent_branch.as_deref(), Some("main"));
        assert_eq!(feat.source, BranchOriginSource::ExactRecorded);
        assert_eq!(feat.lineage_chain, vec!["main", "feat/auth"]);

        fs::write(root.join("b.txt"), "v2\n").expect("write");
        stage_all(&root).expect("stage");
        commit(&root, "auth step").expect("commit");

        let sub = create_branch_from_current(&root, "fix/auth-token").expect("create sub");
        assert_eq!(sub.parent_branch.as_deref(), Some("feat/auth"));
        assert_eq!(sub.lineage_chain, vec!["main", "feat/auth", "fix/auth-token"]);

        // External branch created directly via git CLI (outside CreatingJ)
        assert!(
            Command::new("git")
                .args(["checkout", "-b", "ext/experiment"])
                .current_dir(&root)
                .output()
                .expect("git checkout -b")
                .status
                .success()
        );
        let summary = load_summary(&root).expect("summary");
        assert_eq!(summary.branch, "ext/experiment");
        assert_eq!(summary.origin.parent_branch.as_deref(), Some("fix/auth-token"));
        assert_eq!(
            summary.origin.lineage_chain,
            vec!["main", "feat/auth", "fix/auth-token", "ext/experiment"]
        );

        let _ = fs::remove_dir_all(&root);
    }
}
