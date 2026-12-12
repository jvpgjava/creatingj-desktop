use creatingj_workspace::{is_ignored_dir_name, is_sensitive_relative_path};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

const MAX_SEARCHABLE_FILE_BYTES: u64 = 1_048_576;
const BINARY_SNIFF_BYTES: usize = 512;

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub max_matches: usize,
    pub max_files_scanned: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            max_matches: 200,
            max_files_scanned: 4_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub relative_path: PathBuf,
    pub full_path: PathBuf,
    pub line_number: usize,
    pub column: usize,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchReport {
    pub matches: Vec<SearchMatch>,
    pub files_scanned: usize,
    pub truncated: bool,
}

pub fn search_workspace(root: &Path, raw_query: &str, options: &SearchOptions) -> SearchReport {
    let query = raw_query.trim();
    if query.is_empty() || !root.is_dir() {
        return SearchReport {
            matches: Vec::new(),
            files_scanned: 0,
            truncated: false,
        };
    }

    let needle = if options.case_sensitive {
        query.to_owned()
    } else {
        query.to_ascii_lowercase()
    };

    let mut queue = VecDeque::new();
    queue.push_back(PathBuf::new());

    let mut matches = Vec::new();
    let mut files_scanned = 0usize;
    let mut truncated = false;

    while let Some(rel_dir) = queue.pop_front() {
        let abs_dir = if rel_dir.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(&rel_dir)
        };
        let Ok(entries) = fs::read_dir(&abs_dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel_path = if rel_dir.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                rel_dir.join(&name)
            };

            if ft.is_dir() {
                if !is_ignored_dir_name(&name) {
                    queue.push_back(rel_path);
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }

            let rel_str = rel_path.to_string_lossy();
            if is_sensitive_relative_path(&rel_str) {
                continue;
            }

            if files_scanned >= options.max_files_scanned {
                truncated = true;
                break;
            }
            files_scanned += 1;

            let full_path = entry.path();
            if scan_file(
                &full_path,
                &rel_path,
                &needle,
                options.case_sensitive,
                options.max_matches,
                &mut matches,
            ) {
                truncated = true;
                break;
            }
        }
        if truncated {
            break;
        }
    }

    SearchReport {
        matches,
        files_scanned,
        truncated,
    }
}

pub fn quick_find_files(root: &Path, raw_filter: &str, max_results: usize) -> Vec<PathBuf> {
    let filter = raw_filter.trim().to_ascii_lowercase();
    if !root.is_dir() || max_results == 0 {
        return Vec::new();
    }

    let mut queue = VecDeque::new();
    queue.push_back(PathBuf::new());
    let mut results = Vec::new();
    let mut visited = 0usize;

    while let Some(rel_dir) = queue.pop_front() {
        let abs_dir = if rel_dir.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(&rel_dir)
        };
        let Ok(entries) = fs::read_dir(&abs_dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel_path = if rel_dir.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                rel_dir.join(&name)
            };

            if ft.is_dir() {
                if !is_ignored_dir_name(&name) && visited < 10_000 {
                    queue.push_back(rel_path);
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            visited += 1;
            let rel_str = rel_path.to_string_lossy().replace('\\', "/");
            if filter.is_empty() || rel_str.to_ascii_lowercase().contains(&filter) {
                results.push(rel_path);
                if results.len() >= max_results {
                    return results;
                }
            }
        }
    }
    results
}

fn scan_file(
    full_path: &Path,
    rel_path: &Path,
    needle: &str,
    case_sensitive: bool,
    max_matches: usize,
    out: &mut Vec<SearchMatch>,
) -> bool {
    let Ok(meta) = fs::metadata(full_path) else {
        return false;
    };
    if meta.len() == 0 || meta.len() > MAX_SEARCHABLE_FILE_BYTES {
        return false;
    }

    let Ok(mut sniff_file) = File::open(full_path) else {
        return false;
    };
    let mut probe = [0u8; BINARY_SNIFF_BYTES];
    let n = sniff_file.read(&mut probe).unwrap_or(0);
    if probe[..n].contains(&0) {
        return false;
    }

    let Ok(file) = File::open(full_path) else {
        return false;
    };
    let reader = BufReader::new(file);

    for (idx, line_res) in reader.lines().enumerate() {
        let Ok(line) = line_res else {
            break;
        };
        let col = if case_sensitive {
            line.find(needle)
        } else {
            line.to_ascii_lowercase().find(needle)
        };
        if let Some(byte_col) = col {
            let char_col = line[..byte_col].chars().count();
            let preview: String = line.trim().chars().take(120).collect();
            out.push(SearchMatch {
                relative_path: rel_path.to_path_buf(),
                full_path: full_path.to_path_buf(),
                line_number: idx + 1,
                column: char_col,
                preview,
            });
            if out.len() >= max_matches {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReplaceReport {
    pub files_modified: usize,
    pub occurrences_replaced: usize,
}

pub fn replace_in_workspace(
    root: &Path,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
) -> ReplaceReport {
    if query.is_empty() {
        return ReplaceReport::default();
    }
    let search = search_workspace(
        root,
        query,
        &SearchOptions {
            case_sensitive,
            max_matches: 2_000,
            max_files_scanned: 5_000,
        },
    );
    let mut seen = std::collections::HashSet::new();
    let mut report = ReplaceReport::default();

    for m in search.matches {
        if !seen.insert(m.full_path.clone()) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&m.full_path) else {
            continue;
        };
        let (next, count) = replace_text_occurrences(&content, query, replacement, case_sensitive);
        if count > 0 && fs::write(&m.full_path, next).is_ok() {
            report.files_modified += 1;
            report.occurrences_replaced += count;
        }
    }
    report
}

fn replace_text_occurrences(
    input: &str,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    if case_sensitive {
        let count = input.matches(query).count();
        return (input.replace(query, replacement), count);
    }
    let lower_input = input.to_ascii_lowercase();
    let lower_query = query.to_ascii_lowercase();
    if lower_query.is_empty() {
        return (input.to_owned(), 0);
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let mut count = 0usize;
    while let Some(rel) = lower_input[cursor..].find(&lower_query) {
        let abs = cursor + rel;
        if let Some(prefix) = input.get(cursor..abs) {
            out.push_str(prefix);
            out.push_str(replacement);
            count += 1;
            cursor = abs + query.len();
        } else {
            break;
        }
    }
    if let Some(tail) = input.get(cursor..) {
        out.push_str(tail);
    }
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_text_skips_binaries_ignored_dirs_and_sensitive_files() {
        let root = std::env::temp_dir().join(format!("creatingj-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).expect("mkdir src");
        fs::create_dir_all(root.join("target")).expect("mkdir target");

        fs::write(
            root.join("src/app.rs"),
            "fn start() {\n    let creatingj = true;\n}\n",
        )
        .expect("write app");
        fs::write(root.join("target/gen.rs"), "let creatingj = false;").expect("write target");
        fs::write(root.join(".env"), "CREATINGJ_SECRET=123").expect("write env");
        fs::write(root.join("src/blob.bin"), [0u8, 1, 2, b'c', b'r', b'e']).expect("write bin");

        let report = search_workspace(&root, "creatingj", &SearchOptions::default());
        assert_eq!(report.matches.len(), 1);
        assert_eq!(report.matches[0].line_number, 2);
        assert_eq!(report.matches[0].relative_path, PathBuf::from("src/app.rs"));

        let found = quick_find_files(&root, "app.rs", 10);
        assert_eq!(found, vec![PathBuf::from("src/app.rs")]);

        let _ = fs::remove_dir_all(&root);
    }
}
