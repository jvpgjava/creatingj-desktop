use crate::arch_map::analyze_workspace_architecture;
use crate::devtools::{format_unix_iso, unix_now_secs};
use crate::route_discovery::discover_code_routes;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct OnboardingSnapshot {
    pub workspace_name: String,
    pub frameworks: Vec<String>,
    pub top_dirs: Vec<String>,
    pub manifests: Vec<String>,
    pub total_modules: usize,
    pub total_edges: usize,
    pub module_groups: Vec<String>,
    pub hub_modules: Vec<String>,
    pub cycles: Vec<String>,
    pub external_libs: Vec<String>,
    pub routes_preview: Vec<String>,
    pub total_routes: usize,
    pub project_rules: Vec<String>,
}

/// Cross-references detected stack, auto-discovered HTTP routes, module dependency graph,
/// directory structure, and Project Constitution rules to produce a compact repository snapshot.
#[allow(clippy::too_many_lines)]
pub fn collect_onboarding_snapshot(
    root: &Path,
    frameworks: &[String],
    project_rules: &[String],
) -> OnboardingSnapshot {
    let workspace_name = root
        .file_name()
        .map_or_else(|| "Projeto".to_owned(), |n| n.to_string_lossy().into_owned());

    let mut top_dirs = Vec::new();
    let mut manifests = Vec::new();
    let known_manifests = [
        "readme.md",
        "package.json",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "cargo.toml",
        "pyproject.toml",
        "requirements.txt",
        "go.mod",
        "composer.json",
        "gemfile",
        "dockerfile",
        "docker-compose.yml",
        "docker-compose.yaml",
        "jenkinsfile",
    ];
    if let Ok(rd) = fs::read_dir(root) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "build" | ".git" | "__pycache__" | "vendor"
                )
            {
                continue;
            }
            if entry.path().is_dir() {
                top_dirs.push(name);
            } else if known_manifests.contains(&name.to_ascii_lowercase().as_str()) {
                manifests.push(name);
            }
        }
    }
    top_dirs.sort();
    top_dirs.truncate(16);
    manifests.sort();

    let routes = discover_code_routes(root);
    let total_routes = routes.len();
    let routes_preview: Vec<String> = routes
        .iter()
        .take(20)
        .map(|r| format!("{} {} ({}:{})", r.method.as_str(), r.path, r.rel_path, r.line))
        .collect();

    let arch = analyze_workspace_architecture(root);
    let mut hubs = arch.nodes.clone();
    hubs.sort_by(|a, b| {
        (b.in_degree + b.out_degree)
            .cmp(&(a.in_degree + a.out_degree))
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    let hub_modules: Vec<String> = hubs
        .iter()
        .take(12)
        .map(|n| {
            format!(
                "{} [{}] (in: {}, out: {})",
                n.rel_path, n.language, n.in_degree, n.out_degree
            )
        })
        .collect();

    let cycles: Vec<String> = arch
        .cycles
        .iter()
        .take(6)
        .map(|c| c.join(" -> "))
        .collect();

    let external_libs: Vec<String> = arch
        .external_libs
        .iter()
        .take(15)
        .map(|(lib, cnt)| format!("{lib} ({cnt} refs)"))
        .collect();

    let mut fw_set = BTreeSet::new();
    for f in frameworks {
        if !f.trim().is_empty() {
            fw_set.insert(f.trim().to_owned());
        }
    }
    for r in &routes {
        if !r.framework.trim().is_empty() {
            fw_set.insert(r.framework.trim().to_owned());
        }
    }

    OnboardingSnapshot {
        workspace_name,
        frameworks: fw_set.into_iter().collect(),
        top_dirs,
        manifests,
        total_modules: arch.nodes.len(),
        total_edges: arch.edges.len(),
        module_groups: arch.groups.into_iter().take(12).collect(),
        hub_modules,
        cycles,
        external_libs,
        routes_preview,
        total_routes,
        project_rules: project_rules.to_vec(),
    }
}

/// Builds a rich Modo EDU prompt grounded in the live workspace snapshot to generate an
/// interactive onboarding guide for interns, new engineers, or product stakeholders.
pub fn build_edu_onboarding_prompt(snap: &OnboardingSnapshot) -> String {
    let fw = if snap.frameworks.is_empty() {
        "Não detectado automaticamente (infira pelos manifestos e módulos abaixo)".to_owned()
    } else {
        snap.frameworks.join(", ")
    };
    let dirs = if snap.top_dirs.is_empty() {
        "(nenhum)".to_owned()
    } else {
        snap.top_dirs.join(", ")
    };
    let manifests = if snap.manifests.is_empty() {
        "(nenhum)".to_owned()
    } else {
        snap.manifests.join(", ")
    };
    let hubs = if snap.hub_modules.is_empty() {
        "- Nenhum módulo mapeado".to_owned()
    } else {
        snap.hub_modules
            .iter()
            .map(|h| format!("- {h}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let routes = if snap.routes_preview.is_empty() {
        "- Nenhuma rota HTTP estática detectada (pode ser biblioteca, CLI, mobile ou app desktop)."
            .to_owned()
    } else {
        snap.routes_preview
            .iter()
            .map(|r| format!("- {r}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let cycles = if snap.cycles.is_empty() {
        "- Nenhuma dependência circular detectada.".to_owned()
    } else {
        snap.cycles
            .iter()
            .map(|c| format!("- Ciclo: {c}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let libs = if snap.external_libs.is_empty() {
        "(nenhuma listada)".to_owned()
    } else {
        snap.external_libs.join(", ")
    };
    let rules = if snap.project_rules.is_empty() {
        "- Nenhuma regra cadastrada na Constituição do Projeto ainda.".to_owned()
    } else {
        snap.project_rules
            .iter()
            .map(|r| format!("- {r}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "Atue no MODO EDU (mentor didático para onboarding de novos devs, estagiários e time de produto).\n\
         Gere um **Guia Interativo de Onboarding** completo, claro e bem estruturado em Markdown para o repositório `{}`.\n\
         Use EXCLUSIVAMENTE os fatos reais coletados do workspace abaixo (mais o RAG e a Constituição do Projeto se disponíveis) — não invente arquivos ou endpoints inexistentes.\n\n\
         ### Dados Reais Escaneados do Workspace\n\
         - **Stack / Frameworks detectados:** {fw}\n\
         - **Pastas raiz:** {dirs}\n\
         - **Manifestos encontrados:** {manifests}\n\
         - **Grafo de Arquitetura:** {} módulos, {} dependências internas, grupos: {}\n\
         - **Bibliotecas externas frequentes:** {libs}\n\n\
         **Módulos centrais (Hubs do grafo — maiores conexões):**\n{hubs}\n\n\
         **Rotas / Endpoints descobertos ({} no total, amostra):**\n{routes}\n\n\
         **Alertas de Dependência Circular:**\n{cycles}\n\n\
         **Constituição / Regras de Negócio Ativas do Projeto:**\n{rules}\n\n\
         ### Estrutura Obrigatória do Guia\n\
         1. **Visão Geral & Papel do Produto** (linguagem acessível para dev e negócio)\n\
         2. **Mapa da Stack e Organização de Pastas**\n\
         3. **Por Onde Começar (Trilha de Leitura Guiada)**: 4 a 6 arquivos reais em ordem lógica de leitura, explicando o que observar em cada um\n\
         4. **Fluxos Principais & Endpoints** (ligando rotas/entrada -> regras -> persistência)\n\
         5. **Regras de Negócio Críticas & Guardrails do Projeto**\n\
         6. **Pontos de Atenção e Armadilhas Comuns** (incluindo eventuais ciclos de dependência)\n\
         7. **Checklist Prático do Primeiro Dia** + 3 perguntas rápidas de fixação para o leitor testar o entendimento",
        snap.workspace_name,
        snap.total_modules,
        snap.total_edges,
        if snap.module_groups.is_empty() {
            "-".to_owned()
        } else {
            snap.module_groups.join(", ")
        },
        snap.total_routes
    )
}

#[derive(Debug, Clone)]
pub struct AdrDocument {
    pub number: String,
    pub title: String,
    pub status: String,
    pub date: String,
    pub project_name: String,
    pub author: String,
    pub context_summary: String,
    pub decision_markdown: String,
}

/// Extracts a clean Architecture Decision Record (ADR) from an Architect chat message
/// (plus the immediately preceding user question as context, when available).
pub fn build_adr_from_turn(
    adr_number: usize,
    conversation_title: &str,
    user_question: Option<&str>,
    assistant_answer: &str,
    project_name: &str,
    author: &str,
) -> AdrDocument {
    let number = format!("ADR-{adr_number:03}");
    let inferred_title = infer_adr_title(conversation_title, assistant_answer, user_question);
    let date = format_unix_iso(unix_now_secs())
        .split(' ')
        .next()
        .unwrap_or("2026-01-01")
        .to_owned();
    let context_summary = user_question
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || format!("Decisão arquitetural discutida na conversa \"{conversation_title}\"."),
            |q| q.chars().take(600).collect(),
        );

    AdrDocument {
        number,
        title: inferred_title,
        status: "Proposto".to_owned(),
        date,
        project_name: if project_name.trim().is_empty() {
            "CreatingJ Workspace".to_owned()
        } else {
            project_name.trim().to_owned()
        },
        author: if author.trim().is_empty() {
            "Equipe de Engenharia".to_owned()
        } else {
            author.trim().to_owned()
        },
        context_summary,
        decision_markdown: assistant_answer.trim().to_owned(),
    }
}

fn infer_adr_title(conv_title: &str, assistant_md: &str, user_question: Option<&str>) -> String {
    for line in assistant_md.lines().take(6) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("# ")
            .or_else(|| trimmed.strip_prefix("## "))
        {
            let clean = rest.trim().trim_matches('*');
            if clean.chars().count() >= 6 && clean.chars().count() <= 96 {
                return clean.to_owned();
            }
        }
    }
    let fallback = if !conv_title.trim().is_empty() && conv_title.trim() != "Nova conversa" {
        conv_title.trim()
    } else {
        user_question.unwrap_or("Decisão Arquitetural")
    };
    let clean: String = fallback
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(84)
        .collect();
    if clean.is_empty() {
        "Decisão Arquitetural".to_owned()
    } else {
        clean
    }
}

/// Renders an ADR into clean standard MADR / Nygard Markdown format.
pub fn render_adr_markdown(adr: &AdrDocument) -> String {
    let has_own_sections = adr.decision_markdown.contains("## ")
        || adr.decision_markdown.contains("### ");
    let mut md = String::new();
    let _ = write!(md, "# {}: {}\n\n", adr.number, adr.title);
    let _ = writeln!(md, "- **Status:** {}", adr.status);
    let _ = writeln!(md, "- **Data:** {}", adr.date);
    let _ = writeln!(md, "- **Projeto:** {}", adr.project_name);
    let _ = write!(md, "- **Autor:** {}\n\n", adr.author);
    md.push_str("## Contexto e Motivação\n\n");
    md.push_str(adr.context_summary.trim());
    md.push_str("\n\n");
    if has_own_sections {
        md.push_str("## Decisão Arquitetural e Análise\n\n");
        md.push_str(adr.decision_markdown.trim());
        md.push('\n');
    } else {
        md.push_str("## Decisão Arquitetural\n\n");
        md.push_str(adr.decision_markdown.trim());
        md.push_str("\n\n## Consequências\n\n- Documentar trade-offs, riscos e plano de validação junto ao time.\n");
    }
    md
}

/// Saves an ADR as Markdown into `<output_dir>/<ADR-slug>.md`.
pub fn save_adr_markdown(adr: &AdrDocument, output_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(output_dir)
        .map_err(|e| format!("Não foi possível criar pasta de ADRs: {e}"))?;
    let slug = sanitize_slug(&format!("{}-{}", adr.number, adr.title));
    let path = output_dir.join(format!("{slug}.md"));
    fs::write(&path, render_adr_markdown(adr))
        .map_err(|e| format!("Falha ao salvar ADR Markdown: {e}"))?;
    Ok(path)
}

/// Generates a multi-page native PDF 1.4 file for an ADR inside `<output_dir>/<ADR-slug>.pdf`.
pub fn save_adr_pdf(adr: &AdrDocument, output_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(output_dir)
        .map_err(|e| format!("Não foi possível criar pasta de ADRs: {e}"))?;
    let slug = sanitize_slug(&format!("{}-{}", adr.number, adr.title));
    let path = output_dir.join(format!("{slug}.pdf"));
    let meta = format!(
        "Projeto: {}  |  Status: {}  |  Data: {}  |  Autor: {}",
        adr.project_name, adr.status, adr.date, adr.author
    );
    let body = render_adr_markdown(adr);
    generate_markdown_pdf(
        "ARCHITECTURE DECISION RECORD",
        &format!("{}: {}", adr.number, adr.title),
        &meta,
        &body,
        &path,
    )?;
    Ok(path)
}

/// Generates a multi-page native PDF 1.4 file for an Onboarding Guide (Modo EDU).
pub fn save_onboarding_pdf(
    project_name: &str,
    markdown_body: &str,
    output_dir: &Path,
) -> Result<PathBuf, String> {
    fs::create_dir_all(output_dir)
        .map_err(|e| format!("Não foi possível criar pasta do guia: {e}"))?;
    let slug = sanitize_slug(&format!("onboarding-{project_name}"));
    let path = output_dir.join(format!("{slug}.pdf"));
    let date = format_unix_iso(unix_now_secs());
    let meta = format!("Projeto: {project_name}  |  Modo EDU CreatingJ  |  Gerado em: {date}");
    generate_markdown_pdf(
        "GUIA DE ONBOARDING — MODO EDU",
        &format!("Onboarding Técnico: {project_name}"),
        &meta,
        markdown_body,
        &path,
    )?;
    Ok(path)
}

/// Saves a Markdown Onboarding Guide to `<output_dir>/ONBOARDING-<project>.md`.
pub fn save_onboarding_markdown(
    project_name: &str,
    markdown_body: &str,
    output_dir: &Path,
) -> Result<PathBuf, String> {
    fs::create_dir_all(output_dir)
        .map_err(|e| format!("Não foi possível criar pasta do guia: {e}"))?;
    let slug = sanitize_slug(&format!("ONBOARDING-{project_name}"));
    let path = output_dir.join(format!("{slug}.md"));
    fs::write(&path, markdown_body)
        .map_err(|e| format!("Falha ao salvar guia Markdown: {e}"))?;
    Ok(path)
}

/// Determines the next ADR sequence number inside `adr_dir` (e.g. 1 if empty, N+1 otherwise).
pub fn next_adr_number(adr_dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(adr_dir) else {
        return 1;
    };
    let mut max_num = 0usize;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
        if let Some(rest) = name.strip_prefix("ADR-") {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse::<usize>() {
                max_num = max_num.max(n);
            }
        }
    }
    max_num + 1
}

// ============================================================================
// Pure-Rust Multi-Page Markdown -> PDF 1.4 Renderer (zero external crates)
// ============================================================================

#[derive(Debug, Clone)]
enum PdfBlockLine {
    Heading1(String),
    Heading2(String),
    Heading3(String),
    Paragraph(String),
    Bullet(String),
    CodeLine(String),
    Rule,
    Spacer,
}

fn parse_markdown_lines(markdown: &str) -> Vec<PdfBlockLine> {
    let mut lines = Vec::new();
    let mut in_code = false;
    for raw in markdown.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            lines.push(PdfBlockLine::Spacer);
            continue;
        }
        if in_code {
            for wrapped in wrap_fixed(raw, 86) {
                lines.push(PdfBlockLine::CodeLine(wrapped));
            }
            continue;
        }
        if trimmed.is_empty() {
            lines.push(PdfBlockLine::Spacer);
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            lines.push(PdfBlockLine::Rule);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            for w in wrap_words(&strip_inline_md(h), 78) {
                lines.push(PdfBlockLine::Heading3(w));
            }
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            for w in wrap_words(&strip_inline_md(h), 72) {
                lines.push(PdfBlockLine::Heading2(w));
            }
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            for w in wrap_words(&strip_inline_md(h), 62) {
                lines.push(PdfBlockLine::Heading1(w));
            }
        } else if let Some(b) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            for (i, w) in wrap_words(&strip_inline_md(b), 84).into_iter().enumerate() {
                if i == 0 {
                    lines.push(PdfBlockLine::Bullet(format!("• {w}")));
                } else {
                    lines.push(PdfBlockLine::Bullet(format!("  {w}")));
                }
            }
        } else {
            for w in wrap_words(&strip_inline_md(trimmed), 90) {
                lines.push(PdfBlockLine::Paragraph(w));
            }
        }
    }
    lines
}

fn strip_inline_md(s: &str) -> String {
    s.replace("**", "")
        .replace("__", "")
        .replace('`', "")
}

#[allow(clippy::too_many_lines)]
pub fn generate_markdown_pdf(
    badge: &str,
    title: &str,
    meta_line: &str,
    markdown_body: &str,
    output_path: &Path,
) -> Result<(), String> {
    let blocks = parse_markdown_lines(markdown_body);
    let mut pages_streams: Vec<Vec<u8>> = Vec::new();
    let mut cur = Vec::with_capacity(8192);

    // Page 1 header banner (clean dark editorial navy/slate)
    push_fill_rect(&mut cur, 0.0, 756.0, 595.0, 86.0, (0.09, 0.12, 0.18));
    push_text(&mut cur, "F2", 8.5, 40.0, 822.0, (0.58, 0.72, 0.96), badge);
    let title_lines = wrap_words(title, 58);
    let first_title = title_lines.first().map_or(title, String::as_str);
    push_text(&mut cur, "F2", 16.0, 40.0, 798.0, (1.0, 1.0, 1.0), first_title);
    push_text(&mut cur, "F1", 8.5, 40.0, 772.0, (0.76, 0.80, 0.88), meta_line);

    let mut y = 732.0f32;
    let margin_x = 40.0f32;
    let min_y = 54.0f32;

    let flush_new_page = |pages: &mut Vec<Vec<u8>>, current: &mut Vec<u8>, y_pos: &mut f32| {
        pages.push(std::mem::take(current));
        // Subtle running top bar on continuation pages
        push_fill_rect(current, 0.0, 816.0, 595.0, 26.0, (0.95, 0.96, 0.98));
        push_text(
            current,
            "F2",
            8.5,
            40.0,
            825.0,
            (0.28, 0.33, 0.42),
            &format!("{badge}  —  {}", first_title.chars().take(65).collect::<String>()),
        );
        *y_pos = 790.0;
    };

    for item in blocks {
        let needed = match &item {
            PdfBlockLine::Heading1(_) => 26.0,
            PdfBlockLine::Heading2(_) => 22.0,
            PdfBlockLine::Heading3(_) => 18.0,
            PdfBlockLine::Paragraph(_) | PdfBlockLine::Bullet(_) | PdfBlockLine::Rule => 14.0,
            PdfBlockLine::CodeLine(_) => 12.5,
            PdfBlockLine::Spacer => 8.0,
        };
        if y - needed < min_y {
            flush_new_page(&mut pages_streams, &mut cur, &mut y);
        }

        match item {
            PdfBlockLine::Heading1(t) => {
                y -= 6.0;
                push_text(&mut cur, "F2", 14.0, margin_x, y, (0.09, 0.12, 0.18), &t);
                y -= 6.0;
                push_fill_rect(&mut cur, margin_x, y, 515.0, 1.0, (0.82, 0.85, 0.90));
                y -= 14.0;
            }
            PdfBlockLine::Heading2(t) => {
                y -= 5.0;
                push_text(&mut cur, "F2", 11.5, margin_x, y, (0.14, 0.25, 0.46), &t);
                y -= 17.0;
            }
            PdfBlockLine::Heading3(t) => {
                y -= 3.0;
                push_text(&mut cur, "F2", 10.2, margin_x, y, (0.20, 0.24, 0.32), &t);
                y -= 15.0;
            }
            PdfBlockLine::Paragraph(t) => {
                push_text(&mut cur, "F1", 9.6, margin_x, y, (0.18, 0.21, 0.27), &t);
                y -= 13.8;
            }
            PdfBlockLine::Bullet(t) => {
                push_text(&mut cur, "F1", 9.5, margin_x + 8.0, y, (0.18, 0.21, 0.27), &t);
                y -= 13.6;
            }
            PdfBlockLine::CodeLine(t) => {
                push_fill_rect(&mut cur, margin_x, y - 3.0, 515.0, 12.5, (0.95, 0.96, 0.98));
                push_text(&mut cur, "F3", 8.2, margin_x + 6.0, y, (0.16, 0.20, 0.28), &t);
                y -= 12.5;
            }
            PdfBlockLine::Rule => {
                push_fill_rect(&mut cur, margin_x, y, 515.0, 0.8, (0.84, 0.87, 0.91));
                y -= 12.0;
            }
            PdfBlockLine::Spacer => {
                y -= 6.5;
            }
        }
    }
    pages_streams.push(cur);

    // Stamp page footers
    let total_pages = pages_streams.len();
    for (idx, stream) in pages_streams.iter_mut().enumerate() {
        push_fill_rect(stream, 40.0, 36.0, 515.0, 0.6, (0.86, 0.89, 0.93));
        push_text(
            stream,
            "F1",
            8.2,
            40.0,
            23.0,
            (0.46, 0.50, 0.57),
            &format!(
                "Gerado nativamente pelo CreatingJ Studio — Página {} de {}",
                idx + 1,
                total_pages
            ),
        );
    }

    let pdf_bytes = assemble_text_pdf_1_4(&pages_streams);
    if let Some(parent) = output_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(output_path, pdf_bytes)
        .map_err(|e| format!("Falha ao gravar arquivo PDF: {e}"))?;
    Ok(())
}

fn assemble_text_pdf_1_4(pages: &[Vec<u8>]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let add_obj = |objs: &mut Vec<Vec<u8>>, body: Vec<u8>| -> usize {
        objs.push(body);
        objs.len()
    };

    let catalog_id = add_obj(&mut objects, Vec::new());
    let pages_id = add_obj(&mut objects, Vec::new());
    let font_regular = add_obj(
        &mut objects,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    let font_bold = add_obj(
        &mut objects,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    let font_mono = add_obj(
        &mut objects,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    let mut page_ids = Vec::with_capacity(pages.len());
    for stream in pages {
        let mut content_obj = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        content_obj.extend_from_slice(stream);
        content_obj.extend_from_slice(b"\nendstream");
        let content_id = add_obj(&mut objects, content_obj);
        let page_dict = format!(
            "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_regular} 0 R /F2 {font_bold} 0 R /F3 {font_mono} 0 R >> >> /Contents {content_id} 0 R >>"
        );
        page_ids.push(add_obj(&mut objects, page_dict.into_bytes()));
    }

    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects[catalog_id - 1] = format!("<< /Type /Catalog /Pages {pages_id} 0 R >>").into_bytes();
    objects[pages_id - 1] =
        format!("<< /Type /Pages /Kids [ {kids} ] /Count {} >>", page_ids.len()).into_bytes();

    let mut out = Vec::with_capacity(32 * 1024);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len() + 1);
    offsets.push(0usize);
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = writeln!(out, "{} 0 obj", idx + 1);
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = out.len();
    let _ = writeln!(out, "xref\n0 {}", objects.len() + 1);
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        let _ = writeln!(out, "{off:010} 00000 n ");
    }
    let _ = writeln!(
        out,
        "trailer\n<< /Size {} /Root {catalog_id} 0 R >>\nstartxref\n{xref_pos}\n%%EOF",
        objects.len() + 1
    );
    out
}

fn push_fill_rect(out: &mut Vec<u8>, x: f32, y: f32, w: f32, h: f32, rgb: (f32, f32, f32)) {
    let _ = writeln!(
        out,
        "q {:.3} {:.3} {:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f Q",
        rgb.0, rgb.1, rgb.2
    );
}

fn push_text(
    out: &mut Vec<u8>,
    font: &str,
    size: f32,
    x: f32,
    y: f32,
    rgb: (f32, f32, f32),
    text: &str,
) {
    let _ = write!(
        out,
        "q BT /{font} {size:.1} Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {x:.2} {y:.2} Tm (",
        rgb.0, rgb.1, rgb.2
    );
    write_winansi_escaped(out, text);
    out.extend_from_slice(b") Tj ET Q\n");
}

fn write_winansi_escaped(out: &mut Vec<u8>, text: &str) {
    for ch in text.chars() {
        let b = match ch {
            '—' | '–' => 0x96u8,
            '•' | '·' => 0x95u8,
            '“' | '”' => b'"',
            '‘' | '’' => b'\'',
            '→' => b'>',
            c if (c as u32) >= 32 && (c as u32) <= 255 => c as u8,
            _ => b' ',
        };
        match b {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(b);
            }
            _ => out.push(b),
        }
    }
}

fn wrap_words(input: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in input.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current);
            current = String::new();
            word.clone_into(&mut current);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn wrap_fixed(input: &str, max_chars: usize) -> Vec<String> {
    if input.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in input.chars() {
        if ch == '\t' {
            cur.push_str("  ");
        } else {
            cur.push(ch);
        }
        if cur.chars().count() >= max_chars {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn sanitize_slug(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    let compact: String = cleaned
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if compact.is_empty() {
        "documento".to_owned()
    } else {
        compact
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::new_uuid_v4;

    #[test]
    fn onboarding_snapshot_combines_routes_arch_and_rules() {
        let dir = std::env::temp_dir().join(format!("cj_onboard_{}", new_uuid_v4()));
        fs::create_dir_all(dir.join("src")).expect("mkdir");
        fs::write(dir.join("package.json"), r#"{"name":"demo-api"}"#).expect("pkg");
        fs::write(
            dir.join("src/routes.ts"),
            "import { helper } from './helper';\napp.get('/api/orders', listOrders);\n",
        )
        .expect("routes");
        fs::write(dir.join("src/helper.ts"), "export const helper = () => 1;\n").expect("helper");

        let snap = collect_onboarding_snapshot(
            &dir,
            &["Express".to_owned()],
            &["[BUSINESS_INVARIANT] Pedidos nunca podem ter total negativo".to_owned()],
        );
        assert_eq!(snap.total_routes, 1);
        assert!(snap.total_modules >= 2);
        let prompt = build_edu_onboarding_prompt(&snap);
        assert!(prompt.contains("MODO EDU"));
        assert!(prompt.contains("/api/orders"));
        assert!(prompt.contains("Pedidos nunca podem ter total negativo"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adr_markdown_and_multipage_pdf_generation_work() {
        let dir = std::env::temp_dir().join(format!("cj_adr_{}", new_uuid_v4()));
        let mut long_decision = String::new();
        for i in 1..=45 {
            let _ = writeln!(
                long_decision,
                "- Decisão #{i}: Manter arquitetura hexagonal limpa com isolamento de domínio e testes determinísticos."
            );
        }
        let body = format!(
            "## Contexto\nPrecisamos isolar o domínio.\n\n## Decisão\n{long_decision}\n```rust\nfn main() {{ println!(\"ok\"); }}\n```"
        );
        let adr = build_adr_from_turn(
            1,
            "Arquitetura Hexagonal",
            Some("Qual arquitetura usar no novo serviço?"),
            &body,
            "CreatingJ",
            "João Grando",
        );

        let md_path = save_adr_markdown(&adr, &dir).expect("save md");
        let md_text = fs::read_to_string(&md_path).expect("read md");
        assert!(md_text.contains("# ADR-001:"));
        assert!(md_text.contains("João Grando"));

        let pdf_path = save_adr_pdf(&adr, &dir).expect("save pdf");
        let bytes = fs::read(&pdf_path).expect("read pdf");
        assert!(bytes.starts_with(b"%PDF-1.4"));
        let as_str = String::from_utf8_lossy(&bytes);
        assert!(as_str.contains("/Count 2") || as_str.contains("/Count 3"));
        assert!(as_str.contains("%%EOF"));

        let _ = fs::remove_dir_all(&dir);
    }
}
