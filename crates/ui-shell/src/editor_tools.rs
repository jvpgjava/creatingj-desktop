use creatingj_syntax::LanguageId;
use creatingj_text_editor::TextEditor;
use std::path::Path;
use std::process::Command;

/// Parsed Git merge conflict block (`<<<<<<< ... ======= ... >>>>>>>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflictBlock {
    pub start_line: usize,
    pub sep_line: usize,
    pub end_line: usize,
    pub current_label: String,
    pub incoming_label: String,
    pub current_text: String,
    pub incoming_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Current,
    Incoming,
    Both,
}

/// Scans an editor buffer for Git merge conflict markers.
pub fn detect_merge_conflicts(editor: &TextEditor) -> Vec<MergeConflictBlock> {
    let total = editor.len_lines().min(20_000);
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < total {
        let line = editor.buffer().line_text_without_newline(i);
        if let Some(curr_label) = line.strip_prefix("<<<<<<<") {
            let start_line = i;
            let mut sep_line = None;
            let mut end_line = None;
            let mut incoming_label = String::new();
            let mut j = i + 1;
            while j < total {
                let l = editor.buffer().line_text_without_newline(j);
                if l.starts_with("=======") && sep_line.is_none() {
                    sep_line = Some(j);
                } else if let Some(inc) = l.strip_prefix(">>>>>>>") {
                    end_line = Some(j);
                    inc.trim().clone_into(&mut incoming_label);
                    break;
                }
                j += 1;
            }
            if let (Some(sep), Some(end)) = (sep_line, end_line) {
                let mut current_lines = Vec::new();
                for k in (start_line + 1)..sep {
                    current_lines.push(editor.buffer().line_text_without_newline(k));
                }
                let mut incoming_lines = Vec::new();
                for k in (sep + 1)..end {
                    incoming_lines.push(editor.buffer().line_text_without_newline(k));
                }
                blocks.push(MergeConflictBlock {
                    start_line,
                    sep_line: sep,
                    end_line: end,
                    current_label: curr_label.trim().to_owned(),
                    incoming_label,
                    current_text: current_lines.join("\n"),
                    incoming_text: incoming_lines.join("\n"),
                });
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    blocks
}

/// Resolves a single conflict block directly in the buffer (preserving undo history).
pub fn resolve_merge_conflict(
    editor: &mut TextEditor,
    block: &MergeConflictBlock,
    choice: ConflictChoice,
) -> bool {
    let start_char = editor.buffer().line_to_char(block.start_line);
    let end_char = if block.end_line + 1 < editor.len_lines() {
        editor.buffer().line_to_char(block.end_line + 1)
    } else {
        editor.buffer().len_chars()
    };

    let mut replacement = match choice {
        ConflictChoice::Current => block.current_text.clone(),
        ConflictChoice::Incoming => block.incoming_text.clone(),
        ConflictChoice::Both => {
            if block.current_text.is_empty() {
                block.incoming_text.clone()
            } else if block.incoming_text.is_empty() {
                block.current_text.clone()
            } else {
                format!("{}\n{}", block.current_text, block.incoming_text)
            }
        }
    };
    if block.end_line + 1 < editor.len_lines() && !replacement.is_empty() {
        replacement.push('\n');
    }

    editor.set_cursor_char(start_char, false);
    editor.set_cursor_char(end_char, true);
    editor.insert_text(&replacement);
    true
}

/// Detected runnable test function for Inline Test Runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineTestTarget {
    pub line: usize,
    pub test_name: String,
    pub command: String,
}

/// Detects runnable test declarations on a given line (zero background CPU).
pub fn detect_inline_test_on_line(
    editor: &TextEditor,
    line_idx: usize,
    lang: LanguageId,
    file_path: Option<&Path>,
) -> Option<InlineTestTarget> {
    let text = editor.buffer().line_text_without_newline(line_idx);
    let trimmed = text.trim();

    match lang {
        LanguageId::Rust => {
            if trimmed == "#[test]" || trimmed == "#[tokio::test]" {
                let next = editor.buffer().line_text_without_newline(line_idx + 1);
                if let Some(name) = extract_after_keyword(next.trim(), "fn ") {
                    return Some(InlineTestTarget {
                        line: line_idx,
                        test_name: name.clone(),
                        command: format!("cargo test {name} -- --nocapture"),
                    });
                }
            }
        }
        LanguageId::Python => {
            if let Some(name) = extract_after_keyword(trimmed, "def ")
                && name.starts_with("test_")
            {
                let file_arg = file_path
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map_or_else(String::new, |f| format!(" {f}"));
                return Some(InlineTestTarget {
                    line: line_idx,
                    test_name: name.clone(),
                    command: format!("pytest -k {name}{file_arg}"),
                });
            }
        }
        LanguageId::Java | LanguageId::Kotlin => {
            if trimmed.starts_with("@Test") {
                let next = editor.buffer().line_text_without_newline(line_idx + 1);
                if let Some(name) = extract_java_method_name(next.trim()) {
                    let class_name = file_path
                        .and_then(|p| p.file_stem())
                        .and_then(|n| n.to_str())
                        .unwrap_or("*");
                    return Some(InlineTestTarget {
                        line: line_idx,
                        test_name: name.clone(),
                        command: format!("mvn test -Dtest={class_name}#{name}"),
                    });
                }
            }
        }
        LanguageId::Go => {
            if let Some(name) = extract_after_keyword(trimmed, "func ")
                && name.starts_with("Test")
            {
                return Some(InlineTestTarget {
                    line: line_idx,
                    test_name: name.clone(),
                    command: format!("go test -v -run ^{name}$ ./..."),
                });
            }
        }
        LanguageId::TypeScript
        | LanguageId::Tsx
        | LanguageId::JavaScript
        | LanguageId::Jsx => {
            if (trimmed.starts_with("test(") || trimmed.starts_with("it("))
                && let Some(name) = extract_quoted_title(trimmed)
            {
                return Some(InlineTestTarget {
                    line: line_idx,
                    test_name: name.clone(),
                    command: format!("npx vitest run -t \"{name}\""),
                });
            }
        }
        _ => {}
    }
    None
}

fn extract_after_keyword(line: &str, keyword: &str) -> Option<String> {
    let idx = line.find(keyword)?;
    let rest = &line[idx + keyword.len()..];
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

fn extract_java_method_name(line: &str) -> Option<String> {
    let paren = line.find('(')?;
    let before = line[..paren].trim_end();
    let name = before.split_whitespace().last()?;
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

fn extract_quoted_title(line: &str) -> Option<String> {
    for quote in ['"', '\'', '`'] {
        if let Some(start) = line.find(quote) {
            let rest = &line[start + 1..];
            if let Some(end) = rest.find(quote) {
                let title = rest[..end].trim();
                if !title.is_empty() {
                    return Some(title.to_owned());
                }
            }
        }
    }
    None
}

/// Formats a saved file on demand using locally installed native formatters (0% idle CPU).
pub fn format_file_on_demand(
    file_path: &Path,
    lang: LanguageId,
    workspace_root: Option<&Path>,
) -> Result<String, String> {
    let cwd = workspace_root
        .or_else(|| file_path.parent())
        .unwrap_or_else(|| Path::new("."));
    let path_str = file_path.to_string_lossy().to_string();

    let candidates: &[(&str, &[&str])] = match lang {
        LanguageId::Rust => &[("rustfmt", &["--edition", "2024"])],
        LanguageId::Python => &[("ruff", &["format"]), ("black", &["--quiet"])],
        LanguageId::Go => &[("gofmt", &["-w"])],
        LanguageId::TypeScript
        | LanguageId::Tsx
        | LanguageId::JavaScript
        | LanguageId::Jsx
        | LanguageId::Json
        | LanguageId::Css
        | LanguageId::Scss
        | LanguageId::Html
        | LanguageId::Markdown
        | LanguageId::Yaml => &[("prettier", &["--write"])],
        LanguageId::C | LanguageId::Cpp => &[("clang-format", &["-i"])],
        LanguageId::Zig => &[("zig", &["fmt"])],
        LanguageId::Dart => &[("dart", &["format"])],
        _ => return Err(format!("Nenhum formatador configurado para {}.", lang.display_name())),
    };

    for (prog, args) in candidates {
        let mut cmd = Command::new(prog);
        cmd.args(*args).arg(&path_str).current_dir(cwd);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        match cmd.output() {
            Ok(out) if out.status.success() => {
                return Ok(format!("Formatado com {prog}."));
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                if !stderr.is_empty() {
                    return Err(format!("{prog}: {stderr}"));
                }
            }
            Err(_) => {}
        }
    }

    Err(format!(
        "Formatador para {} não encontrado no PATH.",
        lang.display_name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_resolves_git_merge_conflicts() {
        let raw = "let a = 1;\n<<<<<<< HEAD\nlet x = 10;\n=======\nlet x = 20;\n>>>>>>> feat/x\nlet b = 2;\n";
        let mut editor = TextEditor::from_text(raw, None);
        let conflicts = detect_merge_conflicts(&editor);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].current_text, "let x = 10;");
        assert_eq!(conflicts[0].incoming_text, "let x = 20;");

        assert!(resolve_merge_conflict(
            &mut editor,
            &conflicts[0],
            ConflictChoice::Incoming
        ));
        assert_eq!(
            editor.buffer().to_lf_string(),
            "let a = 1;\nlet x = 20;\nlet b = 2;\n"
        );
    }

    #[test]
    fn detects_inline_tests_for_rust_python_and_js() {
        let rs = TextEditor::from_text("#[test]\nfn my_unit_test() {}\n", None);
        let hit = detect_inline_test_on_line(&rs, 0, LanguageId::Rust, None).expect("rust test");
        assert_eq!(hit.test_name, "my_unit_test");
        assert!(hit.command.contains("cargo test my_unit_test"));

        let py = TextEditor::from_text("def test_login_flow():\n    assert True\n", None);
        let hit_py = detect_inline_test_on_line(&py, 0, LanguageId::Python, None).expect("py test");
        assert_eq!(hit_py.test_name, "test_login_flow");

        let ts = TextEditor::from_text("it('renders login card', () => {});\n", None);
        let hit_ts =
            detect_inline_test_on_line(&ts, 0, LanguageId::TypeScript, None).expect("ts test");
        assert_eq!(hit_ts.test_name, "renders login card");
    }
}
