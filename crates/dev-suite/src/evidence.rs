use crate::browser_e2e::BrowserE2eReport;
use crate::devtools::format_unix_iso;
use crate::os_automation::OsTestReport;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AcceptanceStatus {
    #[default]
    Passed,
    Failed,
    Pending,
}

impl AcceptanceStatus {
    pub const ALL: [Self; 3] = [Self::Passed, Self::Failed, Self::Pending];

    pub fn label(self) -> &'static str {
        match self {
            Self::Passed => "APROVADO",
            Self::Failed => "REPROVADO",
            Self::Pending => "PENDENTE",
        }
    }

    fn pdf_rgb(self) -> (f32, f32, f32) {
        match self {
            Self::Passed => (0.11, 0.56, 0.28),
            Self::Failed => (0.78, 0.17, 0.20),
            Self::Pending => (0.76, 0.52, 0.08),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AcceptanceCriterion {
    pub code: String,
    pub title: String,
    pub expected_behavior: String,
    pub actual_notes: String,
    pub status: AcceptanceStatus,
    pub screenshot_path: Option<PathBuf>,
    pub captured_at: String,
}

impl Default for AcceptanceCriterion {
    fn default() -> Self {
        Self {
            code: "CA-01".to_owned(),
            title: "Fluxo principal autenticado".to_owned(),
            expected_behavior: "Usuário acessa a tela, executa a ação e visualiza confirmação sem erros."
                .to_owned(),
            actual_notes: String::new(),
            status: AcceptanceStatus::Passed,
            screenshot_path: None,
            captured_at: now_iso_utc(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AcceptanceEvidencePack {
    pub story_id: String,
    pub title: String,
    pub environment: String,
    pub tester: String,
    pub criteria: Vec<AcceptanceCriterion>,
}

impl Default for AcceptanceEvidencePack {
    fn default() -> Self {
        Self {
            story_id: "US-001".to_owned(),
            title: "Validação de Critérios de Aceite".to_owned(),
            environment: "Local / Homologação".to_owned(),
            tester: "QA / Dev CreatingJ".to_owned(),
            criteria: vec![AcceptanceCriterion::default()],
        }
    }
}

#[derive(Debug, Clone)]
pub struct GeneratedEvidenceResult {
    pub folder_path: PathBuf,
    pub pdf_path: PathBuf,
    pub copied_screenshots: usize,
    pub total_criteria: usize,
    pub passed_criteria: usize,
}

/// Converts a `BrowserE2eReport` (Playwright-CDP run) into pre-filled acceptance criteria with screenshots.
pub fn criteria_from_browser_report(report: &BrowserE2eReport) -> Vec<AcceptanceCriterion> {
    let ts = now_iso_utc();
    report
        .traces
        .iter()
        .enumerate()
        .map(|(idx, tr)| AcceptanceCriterion {
            code: format!("CA-{:02}", idx + 1),
            title: tr.step_name.clone(),
            expected_behavior: format!("Executar {} com sucesso no navegador.", tr.kind.label()),
            actual_notes: format!("{} ({} ms)", tr.detail, tr.elapsed_ms),
            status: if tr.passed {
                AcceptanceStatus::Passed
            } else {
                AcceptanceStatus::Failed
            },
            screenshot_path: tr.screenshot_path.clone(),
            captured_at: ts.clone(),
        })
        .collect()
}

/// Converts an `OsTestReport` (Desktop/PC run) into pre-filled acceptance criteria with screenshots.
pub fn criteria_from_os_report(report: &OsTestReport) -> Vec<AcceptanceCriterion> {
    let ts = now_iso_utc();
    report
        .results
        .iter()
        .enumerate()
        .map(|(idx, r)| AcceptanceCriterion {
            code: format!("CA-{:02}", idx + 1),
            title: r.step_name.clone(),
            expected_behavior: format!("Validar passo de PC/SO ({}).", r.kind.label()),
            actual_notes: format!("{} ({} ms)", r.detail, r.elapsed_ms),
            status: if r.passed {
                AcceptanceStatus::Passed
            } else {
                AcceptanceStatus::Failed
            },
            screenshot_path: r.artifact_path.clone(),
            captured_at: ts.clone(),
        })
        .collect()
}

/// Generates a self-contained, native PDF 1.4 Acceptance Evidence Report with embedded screenshots
/// inside `<base_output_dir>/<story_id>_<timestamp>/`, also copying each PNG screenshot cleanly.
pub fn generate_acceptance_evidence_pdf(
    pack: &AcceptanceEvidencePack,
    base_output_dir: &Path,
) -> Result<GeneratedEvidenceResult, String> {
    if pack.criteria.is_empty() {
        return Err("Adicione pelo menos 1 Critério de Aceite antes de gerar o PDF.".to_owned());
    }
    let safe_story = sanitize_filename_segment(if pack.story_id.trim().is_empty() {
        "EVIDENCIAS"
    } else {
        pack.story_id.trim()
    });
    let stamp = unix_now_secs();
    let folder_path = base_output_dir.join(format!("{safe_story}_{stamp}"));
    fs::create_dir_all(&folder_path)
        .map_err(|e| format!("Não foi possível criar a pasta de evidências: {e}"))?;

    let mut copied_screenshots = 0usize;
    let mut prepared_images: Vec<Option<EmbeddedJpeg>> = Vec::with_capacity(pack.criteria.len());

    for (idx, crit) in pack.criteria.iter().enumerate() {
        let Some(src) = &crit.screenshot_path else {
            prepared_images.push(None);
            continue;
        };
        if !src.is_file() {
            prepared_images.push(None);
            continue;
        }
        let fallback_code = format!("CA-{:02}", idx + 1);
        let code_slug = sanitize_filename_segment(if crit.code.trim().is_empty() {
            &fallback_code
        } else {
            crit.code.trim()
        });
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("png");
        let dest_img = folder_path.join(format!("{code_slug}_evidencia.{ext}"));
        if fs::copy(src, &dest_img).is_ok() {
            copied_screenshots += 1;
        }
        match encode_image_for_pdf(src) {
            Ok(jpg) => prepared_images.push(Some(jpg)),
            Err(_) => prepared_images.push(None),
        }
    }

    let pdf_bytes = build_pdf_document(pack, &prepared_images);
    let pdf_path = folder_path.join(format!("EVIDENCIAS_{safe_story}.pdf"));
    fs::write(&pdf_path, pdf_bytes)
        .map_err(|e| format!("Erro ao salvar PDF de evidências: {e}"))?;

    let passed_criteria = pack
        .criteria
        .iter()
        .filter(|c| c.status == AcceptanceStatus::Passed)
        .count();

    Ok(GeneratedEvidenceResult {
        folder_path,
        pdf_path,
        copied_screenshots,
        total_criteria: pack.criteria.len(),
        passed_criteria,
    })
}

/// Opens a file (e.g. generated PDF) or folder in the user's native OS viewer/file explorer.
pub fn open_path_in_os(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .args(["/C", "start", "", &path.display().to_string()]);
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("Erro ao abrir '{}': {e}", path.display()))
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Erro ao abrir '{}': {e}", path.display()))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Erro ao abrir '{}': {e}", path.display()))
    }
}

// ---------------------------------------------------------------------------
// Native PDF 1.4 Writer (A4 portrait 595x842pt, WinAnsi PT-BR, DCTDecode JPEG)
// ---------------------------------------------------------------------------

struct EmbeddedJpeg {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

fn encode_image_for_pdf(path: &Path) -> Result<EmbeddedJpeg, String> {
    let img = image::open(path).map_err(|e| format!("Erro ao abrir imagem: {e}"))?;
    let max_dim = 1500u32;
    let resized = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        img
    };
    let rgb = resized.to_rgb8();
    let (w, h) = rgb.dimensions();
    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, 88);
    enc.encode_image(&rgb)
        .map_err(|e| format!("Erro ao codificar JPEG para PDF: {e}"))?;
    Ok(EmbeddedJpeg {
        width: w,
        height: h,
        bytes: out,
    })
}

#[allow(clippy::too_many_lines)]
fn build_pdf_document(
    pack: &AcceptanceEvidencePack,
    images: &[Option<EmbeddedJpeg>],
) -> Vec<u8> {
    // Object numbering:
    // 1: Catalog
    // 2: Pages
    // 3: Font /F1 Helvetica (WinAnsiEncoding)
    // 4: Font /F2 Helvetica-Bold (WinAnsiEncoding)
    // Following objects: pairs/triples for each page (Content stream, optional Image XObject, Page dict)
    let mut objects: Vec<Vec<u8>> = vec![
        Vec::new(), // obj 1
        Vec::new(), // obj 2
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(), // obj 3
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(), // obj 4
    ];

    let mut page_obj_ids: Vec<usize> = Vec::new();

    // --- Page 1: Cover & Summary Table ---
    let summary_stream = build_summary_page_stream(pack);
    let summary_content_id = push_stream_object(&mut objects, &summary_stream);
    let summary_page_id = push_page_object(&mut objects, summary_content_id, None);
    page_obj_ids.push(summary_page_id);

    // --- Pages 2..N: One detailed page per Acceptance Criterion with embedded screenshot ---
    for (idx, crit) in pack.criteria.iter().enumerate() {
        let img_opt = images.get(idx).and_then(Option::as_ref);
        let img_obj_id = img_opt.map(|jpg| push_jpeg_xobject(&mut objects, jpg));
        let stream = build_criterion_page_stream(pack, crit, idx + 1, img_opt);
        let content_id = push_stream_object(&mut objects, &stream);
        let page_id = push_page_object(&mut objects, content_id, img_obj_id);
        page_obj_ids.push(page_id);
    }

    // Fill Catalog (obj 1) and Pages (obj 2)
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    let kids: String = page_obj_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects[1] = format!(
        "<< /Type /Pages /Kids [ {kids} ] /Count {} >>",
        page_obj_ids.len()
    )
    .into_bytes();

    // Assemble final PDF 1.4 binary with exact xref offsets
    let mut pdf: Vec<u8> = Vec::with_capacity(64 * 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets: Vec<usize> = Vec::with_capacity(objects.len() + 1);
    offsets.push(0);

    for (idx, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        let obj_num = idx + 1;
        let _ = writeln!(pdf, "{obj_num} 0 obj");
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = pdf.len();
    let _ = writeln!(pdf, "xref");
    let _ = writeln!(pdf, "0 {}", objects.len() + 1);
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        let _ = writeln!(pdf, "{off:010} 00000 n ");
    }
    let _ = writeln!(pdf, "trailer");
    let _ = writeln!(pdf, "<< /Size {} /Root 1 0 R >>", objects.len() + 1);
    let _ = writeln!(pdf, "startxref");
    let _ = writeln!(pdf, "{xref_offset}");
    pdf.extend_from_slice(b"%%EOF\n");

    pdf
}

fn push_stream_object(objects: &mut Vec<Vec<u8>>, content: &[u8]) -> usize {
    let mut obj = Vec::with_capacity(content.len() + 64);
    let _ = write!(obj, "<< /Length {} >>\nstream\n", content.len());
    obj.extend_from_slice(content);
    obj.extend_from_slice(b"\nendstream");
    objects.push(obj);
    objects.len()
}

fn push_jpeg_xobject(objects: &mut Vec<Vec<u8>>, jpg: &EmbeddedJpeg) -> usize {
    let mut obj = Vec::with_capacity(jpg.bytes.len() + 160);
    let _ = write!(
        obj,
        "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
        jpg.width,
        jpg.height,
        jpg.bytes.len()
    );
    obj.extend_from_slice(&jpg.bytes);
    obj.extend_from_slice(b"\nendstream");
    objects.push(obj);
    objects.len()
}

fn push_page_object(
    objects: &mut Vec<Vec<u8>>,
    content_obj_id: usize,
    image_obj_id: Option<usize>,
) -> usize {
    let xobj_entry = image_obj_id.map_or_else(String::new, |id| {
        format!(" /XObject << /Im1 {id} 0 R >>")
    });
    let page = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >>{xobj_entry} >> /Contents {content_obj_id} 0 R >>"
    );
    objects.push(page.into_bytes());
    objects.len()
}

#[allow(clippy::too_many_lines)]
fn build_summary_page_stream(pack: &AcceptanceEvidencePack) -> Vec<u8> {
    let mut s = Vec::with_capacity(4096);
    // Header banner
    push_fill_rect(&mut s, 0.0, 762.0, 595.0, 80.0, (0.11, 0.22, 0.48));
    push_text(&mut s, "F2", 18.0, 36.0, 806.0, (1.0, 1.0, 1.0), "CreatingJ — Relatório de Evidências de Aceite");
    push_text(
        &mut s,
        "F1",
        10.5,
        36.0,
        782.0,
        (0.84, 0.90, 1.0),
        &format!("História / Tarefa: {} — {}", pack.story_id.trim(), pack.title.trim()),
    );

    // Metadata box
    push_fill_rect(&mut s, 36.0, 680.0, 523.0, 66.0, (0.95, 0.96, 0.98));
    push_stroke_rect(&mut s, 36.0, 680.0, 523.0, 66.0, (0.82, 0.85, 0.90));
    push_text(
        &mut s,
        "F2",
        10.0,
        48.0,
        728.0,
        (0.15, 0.18, 0.24),
        &format!("Ambiente: {}", pack.environment.trim()),
    );
    push_text(
        &mut s,
        "F1",
        10.0,
        48.0,
        710.0,
        (0.25, 0.29, 0.36),
        &format!("Responsável: {}", pack.tester.trim()),
    );
    push_text(
        &mut s,
        "F1",
        10.0,
        48.0,
        692.0,
        (0.25, 0.29, 0.36),
        &format!("Gerado em (UTC): {}", now_iso_utc()),
    );

    let passed = pack
        .criteria
        .iter()
        .filter(|c| c.status == AcceptanceStatus::Passed)
        .count();
    let failed = pack
        .criteria
        .iter()
        .filter(|c| c.status == AcceptanceStatus::Failed)
        .count();
    let pending = pack.criteria.len().saturating_sub(passed + failed);
    let summary_col = if failed > 0 {
        (0.78, 0.17, 0.20)
    } else if pending > 0 {
        (0.76, 0.52, 0.08)
    } else {
        (0.11, 0.56, 0.28)
    };
    push_text(
        &mut s,
        "F2",
        11.5,
        320.0,
        724.0,
        summary_col,
        &format!("Resumo: {passed}/{} Aprovados", pack.criteria.len()),
    );
    push_text(
        &mut s,
        "F1",
        9.5,
        320.0,
        704.0,
        (0.30, 0.34, 0.40),
        &format!("Reprovados: {failed}  |  Pendentes: {pending}"),
    );

    // Table title
    push_text(
        &mut s,
        "F2",
        12.0,
        36.0,
        652.0,
        (0.12, 0.15, 0.22),
        "Índice de Critérios de Aceite Validados",
    );
    push_fill_rect(&mut s, 36.0, 626.0, 523.0, 20.0, (0.16, 0.20, 0.28));
    push_text(&mut s, "F2", 9.0, 44.0, 632.0, (1.0, 1.0, 1.0), "Código");
    push_text(&mut s, "F2", 9.0, 110.0, 632.0, (1.0, 1.0, 1.0), "Critério de Aceite");
    push_text(&mut s, "F2", 9.0, 405.0, 632.0, (1.0, 1.0, 1.0), "Print");
    push_text(&mut s, "F2", 9.0, 470.0, 632.0, (1.0, 1.0, 1.0), "Status");

    let mut y = 606.0f32;
    for (i, crit) in pack.criteria.iter().enumerate() {
        if y < 60.0 {
            break;
        }
        if i % 2 == 1 {
            push_fill_rect(&mut s, 36.0, y - 5.0, 523.0, 20.0, (0.97, 0.98, 0.99));
        }
        let title_clip: String = crit.title.trim().chars().take(52).collect();
        let has_img = crit.screenshot_path.as_ref().is_some_and(|p| p.is_file());
        push_text(&mut s, "F2", 9.0, 44.0, y, (0.12, 0.15, 0.22), crit.code.trim());
        push_text(&mut s, "F1", 9.0, 110.0, y, (0.20, 0.23, 0.30), &title_clip);
        push_text(
            &mut s,
            "F1",
            9.0,
            405.0,
            y,
            (0.32, 0.36, 0.42),
            if has_img { "Sim (PNG)" } else { "Não" },
        );
        push_text(
            &mut s,
            "F2",
            9.0,
            470.0,
            y,
            crit.status.pdf_rgb(),
            crit.status.label(),
        );
        y -= 21.0;
    }

    push_text(
        &mut s,
        "F1",
        8.5,
        36.0,
        24.0,
        (0.45, 0.49, 0.56),
        "Gerado nativamente pelo CreatingJ Studio — Evidências de Critérios de Aceite",
    );
    s
}

fn build_criterion_page_stream(
    pack: &AcceptanceEvidencePack,
    crit: &AcceptanceCriterion,
    page_idx: usize,
    image: Option<&EmbeddedJpeg>,
) -> Vec<u8> {
    let mut s = Vec::with_capacity(4096);
    // Compact top bar
    push_fill_rect(&mut s, 0.0, 796.0, 595.0, 46.0, (0.11, 0.22, 0.48));
    push_text(
        &mut s,
        "F2",
        13.0,
        36.0,
        814.0,
        (1.0, 1.0, 1.0),
        &format!("{} — {}", crit.code.trim(), crit.title.trim()),
    );

    // Status pill
    let (sr, sg, sb) = crit.status.pdf_rgb();
    push_fill_rect(&mut s, 468.0, 807.0, 92.0, 22.0, (sr, sg, sb));
    push_text(&mut s, "F2", 9.5, 482.0, 814.0, (1.0, 1.0, 1.0), crit.status.label());

    let mut y = 772.0f32;
    push_text(
        &mut s,
        "F1",
        9.0,
        36.0,
        y,
        (0.42, 0.46, 0.52),
        &format!(
            "História: {}  |  Ambiente: {}  |  Registro: {}",
            pack.story_id.trim(),
            pack.environment.trim(),
            crit.captured_at.trim()
        ),
    );
    y -= 22.0;

    push_text(&mut s, "F2", 10.5, 36.0, y, (0.12, 0.15, 0.22), "Critério / Comportamento Esperado:");
    y -= 15.0;
    for line in wrap_text(&crit.expected_behavior, 92).into_iter().take(4) {
        push_text(&mut s, "F1", 9.5, 36.0, y, (0.20, 0.24, 0.30), &line);
        y -= 13.5;
    }

    if !crit.actual_notes.trim().is_empty() {
        y -= 6.0;
        push_text(&mut s, "F2", 10.5, 36.0, y, (0.12, 0.15, 0.22), "Resultado / Observações:");
        y -= 15.0;
        for line in wrap_text(&crit.actual_notes, 92).into_iter().take(4) {
            push_text(&mut s, "F1", 9.5, 36.0, y, (0.20, 0.24, 0.30), &line);
            y -= 13.5;
        }
    }

    y -= 12.0;
    let box_bottom = 48.0f32;
    let avail_h = (y - box_bottom).max(160.0);
    let avail_w = 523.0f32;

    if let Some(jpg) = image {
        let iw = jpg.width.max(1) as f32;
        let ih = jpg.height.max(1) as f32;
        let scale = (avail_w / iw).min(avail_h / ih);
        let draw_w = iw * scale;
        let draw_h = ih * scale;
        let draw_x = 36.0 + (avail_w - draw_w) * 0.5;
        let draw_y = box_bottom + (avail_h - draw_h) * 0.5;

        push_stroke_rect(&mut s, draw_x - 2.0, draw_y - 2.0, draw_w + 4.0, draw_h + 4.0, (0.76, 0.80, 0.86));
        let _ = writeln!(s, "q {draw_w:.2} 0 0 {draw_h:.2} {draw_x:.2} {draw_y:.2} cm /Im1 Do Q");
    } else {
        push_fill_rect(&mut s, 36.0, box_bottom + 40.0, avail_w, 80.0, (0.96, 0.97, 0.99));
        push_stroke_rect(&mut s, 36.0, box_bottom + 40.0, avail_w, 80.0, (0.84, 0.87, 0.92));
        push_text(
            &mut s,
            "F1",
            10.0,
            195.0,
            box_bottom + 76.0,
            (0.45, 0.49, 0.56),
            "Nenhum print anexado a este critério.",
        );
    }

    push_text(
        &mut s,
        "F1",
        8.5,
        36.0,
        24.0,
        (0.45, 0.49, 0.56),
        &format!(
            "CreatingJ Studio — Evidência {} de {} ({})",
            page_idx,
            pack.criteria.len(),
            pack.story_id.trim()
        ),
    );
    s
}

fn push_fill_rect(out: &mut Vec<u8>, x: f32, y: f32, w: f32, h: f32, rgb: (f32, f32, f32)) {
    let _ = writeln!(
        out,
        "q {:.3} {:.3} {:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f Q",
        rgb.0, rgb.1, rgb.2
    );
}

fn push_stroke_rect(out: &mut Vec<u8>, x: f32, y: f32, w: f32, h: f32, rgb: (f32, f32, f32)) {
    let _ = writeln!(
        out,
        "q 0.8 w {:.3} {:.3} {:.3} RG {x:.2} {y:.2} {w:.2} {h:.2} re S Q",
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

fn wrap_text(input: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in input.lines() {
        let mut current = String::new();
        for word in raw_line.split_whitespace() {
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
    }
    if lines.is_empty() {
        lines.push("-".to_owned());
    }
    lines
}

fn sanitize_filename_segment(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "evidencia".to_owned()
    } else {
        cleaned
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn now_iso_utc() -> String {
    format_unix_iso(unix_now_secs())
}
