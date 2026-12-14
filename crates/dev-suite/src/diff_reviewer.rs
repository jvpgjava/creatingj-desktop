use regex::Regex;
use serde::Deserialize;
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReviewSeverity {
    Critical,
    Warning,
    Suggestion,
}

impl ReviewSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "CRÍTICO",
            Self::Warning => "AVISO",
            Self::Suggestion => "SUGESTÃO",
        }
    }

    pub fn parse(raw: &str) -> Self {
        let up = raw.trim().to_uppercase();
        if up.contains("CRIT")
            || up.contains("CRÍT")
            || up.contains("HIGH")
            || up.contains("ERROR")
            || up.contains("BLOCK")
        {
            Self::Critical
        } else if up.contains("WARN") || up.contains("AVIS") || up.contains("MED") {
            Self::Warning
        } else {
            Self::Suggestion
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffReviewFinding {
    pub severity: ReviewSeverity,
    pub category: String,
    pub file: String,
    pub line: usize,
    pub title: String,
    pub detail: String,
    pub rule_ref: Option<String>,
    pub original_snippet: Option<String>,
    pub fix_snippet: Option<String>,
    pub applied: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DiffReviewReport {
    pub branch: String,
    pub base_ref: String,
    pub summary: String,
    pub findings: Vec<DiffReviewFinding>,
    pub raw_markdown: String,
}

impl DiffReviewReport {
    pub fn critical_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == ReviewSeverity::Critical)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == ReviewSeverity::Warning)
            .count()
    }

    pub fn suggestion_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == ReviewSeverity::Suggestion)
            .count()
    }

    pub fn export_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# Revisão Automática de Diff / PR — CreatingJ\n\n");
        let _ = write!(
            out,
            "- **Branch:** `{}`\n- **Base comparada:** `{}`\n- **Achados:** {} crítico(s), {} aviso(s), {} sugestão(ões)\n\n",
            self.branch,
            self.base_ref,
            self.critical_count(),
            self.warning_count(),
            self.suggestion_count()
        );
        if !self.summary.trim().is_empty() {
            out.push_str("## Resumo\n\n");
            out.push_str(self.summary.trim());
            out.push_str("\n\n");
        }
        out.push_str("## Achados\n\n");
        if self.findings.is_empty() {
            out.push_str("Nenhum problema crítico, aviso ou violação encontrado neste diff.\n");
        } else {
            for (idx, f) in self.findings.iter().enumerate() {
                let status = if f.applied { " *(fix aplicado)*" } else { "" };
                let _ = write!(
                    out,
                    "### {}. [{}] {} — `{}:{}`{}\n\n",
                    idx + 1,
                    f.severity.label(),
                    f.title,
                    f.file,
                    f.line,
                    status
                );
                let _ = writeln!(out, "- **Categoria:** {}", f.category);
                if let Some(rule) = &f.rule_ref {
                    let _ = writeln!(out, "- **Regra / Princípio:** {rule}");
                }
                let _ = write!(out, "\n{}\n\n", f.detail);
                if let Some(fix) = &f.fix_snippet {
                    out.push_str("**Sugestão de correção:**\n```\n");
                    out.push_str(fix);
                    out.push_str("\n```\n\n");
                }
            }
        }
        out
    }
}

/// Builds a strict, structured Diff/PR Review prompt grounded in the Project Constitution,
/// Clean Code, security checks, and exact hunk line numbers so the IDE can jump and apply fixes.
pub fn build_structured_diff_review_prompt(
    branch: &str,
    base_ref: &str,
    safe_diff: &str,
    project_rules: &[String],
) -> String {
    let rules_block = if project_rules.is_empty() {
        "Nenhuma regra customizada carregada localmente (aplique Clean Code, SOLID, segurança OWASP e boas práticas da stack).".to_owned()
    } else {
        project_rules
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{}. {r}", i + 1))
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "Você é o Revisor Automático de Diff/PR do CreatingJ Studio.\n\
         Analise EXCLUSIVAMENTE o `git diff` abaixo (branch `{branch}` comparada contra `{base_ref}`).\n\
         Verifique rigorosamente:\n\
         1. Violações da Constituição / Regras de Negócio do Projeto;\n\
         2. Bugs lógicos, null/panic, race conditions, tratamento de erro ausente;\n\
         3. Falhas de segurança (injeção, vazamento de segredos, SSRF, auth/RBAC, path traversal);\n\
         4. Clean Code, coesão, nomes claros, duplicação, performance.\n\n\
         Não invente arquivos ou linhas que não apareçam no diff. Se o diff estiver bom, retorne `findings: []`.\n\n\
         ### Constituição / Regras Ativas do Projeto\n\
         {rules_block}\n\n\
         ### Formato OBRIGATÓRIO de resposta\n\
         Responda com UM único bloco JSON cercado por ```json ... ``` seguindo exatamente este schema:\n\
         ```json\n\
         {{\n\
           \"summary\": \"Resumo objetivo em português do estado do diff e prontidão para PR\",\n\
           \"findings\": [\n\
             {{\n\
               \"severity\": \"CRITICAL\" | \"WARNING\" | \"SUGGESTION\",\n\
               \"category\": \"BUG\" | \"SEGURANCA\" | \"CONSTITUICAO\" | \"CLEAN_CODE\" | \"PERFORMANCE\",\n\
               \"file\": \"caminho/relativo/do/arquivo.ext\",\n\
               \"line\": 42,\n\
               \"title\": \"Título curto e claro do problema\",\n\
               \"detail\": \"Explicação objetiva do risco/violação e por que corrigir\",\n\
               \"ruleRef\": \"Nome da regra do projeto ou princípio Clean Code (opcional)\",\n\
               \"originalSnippet\": \"trecho EXATO como aparece no arquivo novo (opcional, para aplicar fix em 1 clique)\",\n\
               \"fixSnippet\": \"trecho corrigido pronto para substituir originalSnippet (opcional)\"\n\
             }}\n\
           ]\n\
         }}\n\
         ```\n\n\
         ### Git Diff\n\
         ```diff\n\
         {safe_diff}\n\
         ```"
    )
}

#[derive(Debug, Deserialize)]
struct RawReviewPayload {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    findings: Vec<RawReviewFinding>,
}

#[derive(Debug, Deserialize)]
struct RawReviewFinding {
    #[serde(default)]
    severity: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    file: String,
    #[serde(default)]
    line: usize,
    #[serde(default)]
    title: String,
    #[serde(default)]
    detail: String,
    #[serde(default, alias = "rule_ref", alias = "ruleRef")]
    rule_ref: Option<String>,
    #[serde(default, alias = "original_snippet", alias = "originalSnippet")]
    original_snippet: Option<String>,
    #[serde(default, alias = "fix_snippet", alias = "fixSnippet")]
    fix_snippet: Option<String>,
}

/// Parses the LLM response into a structured `DiffReviewReport`, supporting JSON blocks and
/// falling back to structured Markdown bullet parsing if the model ignored JSON formatting.
pub fn parse_diff_review_response(
    branch: &str,
    base_ref: &str,
    raw_response: &str,
) -> DiffReviewReport {
    let mut report = DiffReviewReport {
        branch: branch.to_owned(),
        base_ref: base_ref.to_owned(),
        summary: String::new(),
        findings: Vec::new(),
        raw_markdown: raw_response.trim().to_owned(),
    };

    if let Some(json_str) = extract_json_payload(raw_response)
        && let Ok(parsed) = serde_json::from_str::<RawReviewPayload>(&json_str)
    {
        parsed.summary.trim().clone_into(&mut report.summary);
        report.findings = parsed
            .findings
            .into_iter()
            .filter(|f| !f.title.trim().is_empty() || !f.detail.trim().is_empty())
            .map(|f| DiffReviewFinding {
                severity: ReviewSeverity::parse(&f.severity),
                category: if f.category.trim().is_empty() {
                    "GERAL".to_owned()
                } else {
                    f.category.trim().to_uppercase()
                },
                file: clean_rel_path(&f.file),
                line: f.line.max(1),
                title: if f.title.trim().is_empty() {
                    "Ponto de atenção no diff".to_owned()
                } else {
                    f.title.trim().to_owned()
                },
                detail: f.detail.trim().to_owned(),
                rule_ref: f
                    .rule_ref
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                original_snippet: f
                    .original_snippet
                    .filter(|s| !s.trim().is_empty()),
                fix_snippet: f.fix_snippet.filter(|s| !s.trim().is_empty()),
                applied: false,
            })
            .collect();
        report
            .findings
            .sort_by_key(|f| (f.severity, f.file.clone(), f.line));
        if report.summary.is_empty() {
            report.summary = default_summary(&report);
        }
        return report;
    }

    // Fallback parser for Markdown bullet findings like:
    // - [CRÍTICO] src/app.rs:42 — Descrição do problema
    report.findings = parse_markdown_fallback_findings(raw_response);
    report.findings.sort_by_key(|f| (f.severity, f.file.clone(), f.line));
    report.summary = if report.findings.is_empty() {
        raw_response
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("```"))
            .unwrap_or("Revisão concluída.")
            .to_owned()
    } else {
        default_summary(&report)
    };
    report
}

fn default_summary(report: &DiffReviewReport) -> String {
    if report.findings.is_empty() {
        "Nenhum problema encontrado. Diff pronto para commit/PR.".to_owned()
    } else {
        format!(
            "Revisão concluída: {} crítico(s), {} aviso(s) e {} sugestão(ões).",
            report.critical_count(),
            report.warning_count(),
            report.suggestion_count()
        )
    }
}

fn extract_json_payload(raw: &str) -> Option<String> {
    if let Some(start_fence) = raw.find("```json") {
        let after = &raw[start_fence + 7..];
        if let Some(end_fence) = after.find("```") {
            return Some(after[..end_fence].trim().to_owned());
        }
    }
    if let Some(start_fence) = raw.find("```") {
        let after = &raw[start_fence + 3..];
        let body = after.split_once('\n').map_or(after, |(_, b)| b);
        if let Some(end_fence) = body.find("```") {
            let candidate = body[..end_fence].trim();
            if candidate.starts_with('{') {
                return Some(candidate.to_owned());
            }
        }
    }
    let first_brace = raw.find('{')?;
    let last_brace = raw.rfind('}')?;
    if last_brace > first_brace {
        Some(raw[first_brace..=last_brace].trim().to_owned())
    } else {
        None
    }
}

fn parse_markdown_fallback_findings(raw: &str) -> Vec<DiffReviewFinding> {
    let re = Regex::new(
        r"(?i)\[(CR[ÍI]TICO|CRITICAL|AVISO|WARNING|SUGEST[ÃA]O|SUGGESTION)\]\s*`?([A-Za-z0-9_./\\-]+\.[A-Za-z0-9_]+):(\d+)`?\s*(?:[-—–:]\s*)?(.*)",
    )
    .expect("valid regex");
    let mut out = Vec::new();
    for line in raw.lines() {
        if let Some(cap) = re.captures(line) {
            let sev = ReviewSeverity::parse(cap.get(1).map_or("", |m| m.as_str()));
            let file = clean_rel_path(cap.get(2).map_or("", |m| m.as_str()));
            let line_no = cap
                .get(3)
                .and_then(|m| m.as_str().parse::<usize>().ok())
                .unwrap_or(1)
                .max(1);
            let rest = cap.get(4).map_or("", |m| m.as_str()).trim();
            out.push(DiffReviewFinding {
                severity: sev,
                category: "REVISAO".to_owned(),
                file,
                line: line_no,
                title: if rest.is_empty() {
                    "Achado de revisão".to_owned()
                } else {
                    rest.chars().take(90).collect()
                },
                detail: rest.to_owned(),
                rule_ref: None,
                original_snippet: None,
                fix_snippet: None,
                applied: false,
            });
        }
    }
    out
}

fn clean_rel_path(raw: &str) -> String {
    raw.trim()
        .trim_matches('`')
        .replace('\\', "/")
        .trim_start_matches("a/")
        .trim_start_matches("b/")
        .trim_start_matches("./")
        .to_owned()
}

/// Safely resolves a finding's relative file path inside `workspace_root`, rejecting traversal
/// and sensitive files.
pub fn resolve_finding_path(workspace_root: &Path, rel_file: &str) -> Result<PathBuf, String> {
    let cleaned = clean_rel_path(rel_file);
    if cleaned.is_empty() {
        return Err("Arquivo não especificado neste achado.".to_owned());
    }
    let rel = Path::new(&cleaned);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(format!("Caminho inválido fora do workspace: {cleaned}"));
    }
    let low = cleaned.to_ascii_lowercase();
    let blocked_ext = Path::new(&low).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("pem") || ext.eq_ignore_ascii_case("key")
    });
    if low == ".env" || low.ends_with("/.env") || low.contains(".env.") || blocked_ext {
        return Err(format!("Alteração automática bloqueada em arquivo sensível: {cleaned}"));
    }
    let joined = workspace_root.join(rel);
    let canon_root = fs::canonicalize(workspace_root)
        .map_err(|e| format!("Workspace inválido: {e}"))?;
    let canon_file = fs::canonicalize(&joined)
        .map_err(|e| format!("Arquivo não encontrado ({cleaned}): {e}"))?;
    if !canon_file.starts_with(&canon_root) {
        return Err(format!("Caminho escapou do workspace: {cleaned}"));
    }
    Ok(canon_file)
}

/// Applies the AI-suggested fix snippet to the target file inside `workspace_root` using exact
/// match nearest to `finding.line`, preserving line endings (CRLF or LF).
pub fn apply_finding_fix(
    workspace_root: &Path,
    finding: &DiffReviewFinding,
) -> Result<PathBuf, String> {
    let Some(orig_raw) = finding.original_snippet.as_deref() else {
        return Err("Este achado não possui trecho original para auto-fix — use 'Ir para linha'.".to_owned());
    };
    let Some(fix_raw) = finding.fix_snippet.as_deref() else {
        return Err("Este achado não possui sugestão de código pronta — use 'Ir para linha'.".to_owned());
    };
    let path = resolve_finding_path(workspace_root, &finding.file)?;
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("Falha ao ler {}: {e}", finding.file))?;

    let uses_crlf = content.contains("\r\n");
    let norm_content = content.replace("\r\n", "\n");
    let norm_orig = orig_raw.replace("\r\n", "\n");
    let norm_fix = fix_raw.replace("\r\n", "\n");

    let target_byte = find_match_nearest_line(&norm_content, &norm_orig, finding.line)
        .or_else(|| {
            let trimmed = norm_orig.trim();
            if trimmed.is_empty() {
                None
            } else {
                find_match_nearest_line(&norm_content, trimmed, finding.line)
            }
        })
        .ok_or_else(|| {
            format!(
                "O trecho original não bate literalmente com {} (talvez o arquivo já foi editado). Use 'Ir para linha'.",
                finding.file
            )
        })?;

    let matched_len = if norm_content[target_byte..].starts_with(&norm_orig) {
        norm_orig.len()
    } else {
        norm_orig.trim().len()
    };

    let mut updated = String::with_capacity(norm_content.len() + norm_fix.len());
    updated.push_str(&norm_content[..target_byte]);
    updated.push_str(&norm_fix);
    updated.push_str(&norm_content[target_byte + matched_len..]);

    let final_content = if uses_crlf {
        updated.replace('\n', "\r\n")
    } else {
        updated
    };
    fs::write(&path, final_content)
        .map_err(|e| format!("Falha ao gravar correção em {}: {e}", finding.file))?;
    Ok(path)
}

fn find_match_nearest_line(haystack: &str, needle: &str, target_line_1based: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    let mut offset = 0usize;
    while let Some(pos) = haystack[offset..].find(needle) {
        let abs = offset + pos;
        let line_no = haystack[..abs].bytes().filter(|&b| b == b'\n').count() + 1;
        let dist = line_no.abs_diff(target_line_1based.max(1));
        if best.is_none_or(|(_, best_dist)| dist < best_dist) {
            best = Some((abs, dist));
        }
        offset = abs + 1;
        while offset < haystack.len() && !haystack.is_char_boundary(offset) {
            offset += 1;
        }
        if offset >= haystack.len() {
            break;
        }
    }
    best.map(|(abs, _)| abs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::new_uuid_v4;

    #[test]
    fn parses_json_review_and_sorts_by_severity() {
        let raw = r#"Aqui está a revisão:
```json
{
  "summary": "Encontrada 1 falha crítica e 1 sugestão.",
  "findings": [
    {
      "severity": "SUGGESTION",
      "category": "CLEAN_CODE",
      "file": "b/src/service.rs",
      "line": 22,
      "title": "Extrair constante mágica",
      "detail": "Substitua 86400 por SECONDS_PER_DAY.",
      "ruleRef": "Clean Code"
    },
    {
      "severity": "CRITICAL",
      "category": "SEGURANCA",
      "file": "src/auth.rs",
      "line": 10,
      "title": "Comparação insegura de token",
      "detail": "Use comparação em tempo constante.",
      "ruleRef": "Constituição #1",
      "originalSnippet": "if token == expected {",
      "fixSnippet": "if constant_time_eq(token, expected) {"
    }
  ]
}
```"#;
        let report = parse_diff_review_response("feat/auth", "main", raw);
        assert_eq!(report.critical_count(), 1);
        assert_eq!(report.suggestion_count(), 1);
        assert_eq!(report.findings[0].severity, ReviewSeverity::Critical);
        assert_eq!(report.findings[0].file, "src/auth.rs");
        assert_eq!(report.findings[1].file, "src/service.rs");
        assert!(report.export_markdown().contains("Comparação insegura de token"));
    }

    #[test]
    fn parses_markdown_fallback_findings() {
        let raw = "- [CRÍTICO] src/order.java:88 — Pedido sem validação de saldo\n- [AVISO] src/order.java:102 — Evite catch vazio";
        let report = parse_diff_review_response("feat/orders", "develop", raw);
        assert_eq!(report.findings.len(), 2);
        assert_eq!(report.findings[0].severity, ReviewSeverity::Critical);
        assert_eq!(report.findings[0].line, 88);
        assert_eq!(report.findings[1].severity, ReviewSeverity::Warning);
    }

    #[test]
    fn applies_finding_fix_safely_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("cj_diff_rev_{}", new_uuid_v4()));
        fs::create_dir_all(dir.join("src")).expect("mkdir");
        fs::write(
            dir.join("src/demo.rs"),
            "fn a() {\n    let x = 1;\n}\nfn b() {\n    let x = 1;\n}\n",
        )
        .expect("write");

        let finding = DiffReviewFinding {
            severity: ReviewSeverity::Warning,
            category: "BUG".to_owned(),
            file: "src/demo.rs".to_owned(),
            line: 5,
            title: "Corrigir valor em b".to_owned(),
            detail: "Usar 2 em b()".to_owned(),
            rule_ref: None,
            original_snippet: Some("    let x = 1;".to_owned()),
            fix_snippet: Some("    let x = 2;".to_owned()),
            applied: false,
        };
        let patched = apply_finding_fix(&dir, &finding).expect("apply fix");
        let after = fs::read_to_string(patched).expect("read");
        assert_eq!(
            after,
            "fn a() {\n    let x = 1;\n}\nfn b() {\n    let x = 2;\n}\n"
        );

        let evil = DiffReviewFinding {
            file: "../secret.txt".to_owned(),
            ..finding
        };
        assert!(apply_finding_fix(&dir, &evil).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
