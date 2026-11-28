use creatingj_workspace::safe_resolve;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

const MAX_DIFF_BYTES: usize = 256 * 1024;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSummary {
    pub branch: String,
    pub files: Vec<GitFileStatus>,
}

pub fn load_summary(root: &Path) -> Result<GitSummary, GitError> {
    let branch = current_branch(root)?;
    let files = status(root)?;
    Ok(GitSummary { branch, files })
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
    use std::fs;

    #[test]
    fn lists_status_stages_unstages_and_blocks_traversal_in_real_git_repo() {
        let root = std::env::temp_dir().join(format!("creatingj-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("mkdir");

        let init = Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(&root)
            .output()
            .expect("git init");
        assert!(init.status.success());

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
}
