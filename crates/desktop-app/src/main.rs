use creatingj_settings::StudioSettings;
use creatingj_syntax::{LanguageId, LexerState, highlight_line};
use creatingj_telemetry::{BaselineReport, measure_current_process_rss_kib};
use creatingj_text_buffer::TextBuffer;
use creatingj_ui_shell::{StudioShellApp, TAGLINE, build_window_icon, decode_mascot_png};
use eframe::egui;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!(
            "creatingj-studio {} — {}",
            env!("CARGO_PKG_VERSION"),
            TAGLINE
        );
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--smoke-check") {
        return run_smoke_check();
    }

    if args.iter().any(|a| a == "--bench-baseline") {
        return run_bench_baseline();
    }

    let initial_path = args.first().map(PathBuf::from);
    let settings = load_user_settings();
    if let Err(err) = settings.validate() {
        eprintln!("Configuração inválida: {err}");
        return ExitCode::FAILURE;
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("CreatingJ Studio")
        .with_inner_size([1240.0, 780.0])
        .with_min_inner_size([640.0, 420.0]);

    if let Some(icon) = build_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        multisampling: 0,
        ..Default::default()
    };

    match eframe::run_native(
        "CreatingJ Studio",
        native_options,
        Box::new(move |_cc| Ok(Box::new(StudioShellApp::new(settings, initial_path)))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Falha ao iniciar CreatingJ Studio: {err}");
            ExitCode::FAILURE
        }
    }
}

fn load_user_settings() -> StudioSettings {
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"));
    if let Some(home_dir) = home {
        let cfg_path = PathBuf::from(home_dir)
            .join(".creatingj")
            .join("studio-settings.json");
        if let Ok(loaded) = StudioSettings::load_or_default(&cfg_path) {
            return loaded;
        }
    }
    StudioSettings::default_workspace_layout()
}

fn run_smoke_check() -> ExitCode {
    let settings = StudioSettings::default_workspace_layout();
    if let Err(err) = settings.validate() {
        eprintln!("Smoke check falhou na validação de settings: {err}");
        return ExitCode::FAILURE;
    }
    if let Err(err) = decode_mascot_png() {
        eprintln!("Smoke check falhou ao decodificar mascote: {err}");
        return ExitCode::FAILURE;
    }
    if build_window_icon().is_none() {
        eprintln!("Smoke check falhou ao gerar ícone da janela.");
        return ExitCode::FAILURE;
    }
    let mut buf = TextBuffer::from_raw_text("fn main() {}\r\n");
    if buf.insert(buf.len_chars(), "// ok\n").is_err() || buf.undo().is_none() {
        eprintln!("Smoke check falhou no núcleo de buffer.");
        return ExitCode::FAILURE;
    }
    println!(
        "creatingj-studio {} smoke-check OK ({}/{})",
        env!("CARGO_PKG_VERSION"),
        env::consts::OS,
        env::consts::ARCH
    );
    ExitCode::SUCCESS
}

fn run_bench_baseline() -> ExitCode {
    let start_total = Instant::now();
    let settings = StudioSettings::default_workspace_layout();
    if let Err(err) = settings.validate() {
        eprintln!("Erro na validação de settings: {err}");
        return ExitCode::FAILURE;
    }

    let mascot_start = Instant::now();
    if let Err(err) = decode_mascot_png() {
        eprintln!("Erro ao decodificar mascote: {err}");
        return ExitCode::FAILURE;
    }
    let mascot_decode_us = u64::try_from(mascot_start.elapsed().as_micros()).unwrap_or(u64::MAX);
    let cold_init_us = u64::try_from(start_total.elapsed().as_micros()).unwrap_or(u64::MAX);

    let mut huge_raw = String::with_capacity(2_600_000);
    for i in 0..100_000 {
        huge_raw.push_str("fn handler_");
        huge_raw.push_str(&i.to_string());
        huge_raw.push_str("() { let ok = true; }\n");
    }
    let mut big_buf = TextBuffer::from_raw_text(&huge_raw);
    let vp_start = Instant::now();
    let visible = big_buf.visible_lines(50_000, 45);
    let buffer_100k_viewport_us = u64::try_from(vp_start.elapsed().as_micros()).unwrap_or(u64::MAX);
    debug_assert_eq!(visible.len(), 45);

    let insert_start = Instant::now();
    let mut cursor = big_buf.line_to_char(50_000);
    for _ in 0..1_000 {
        if let Ok(next) = big_buf.insert(cursor, "a") {
            cursor = next;
        }
    }
    let buffer_1k_inserts_us =
        u64::try_from(insert_start.elapsed().as_micros()).unwrap_or(u64::MAX);
    drop(big_buf);
    drop(huge_raw);

    let syntax_sample = "pub fn processar(texto: &str) -> Result<usize, String> { /* comentário ação */ Ok(texto.len()) }";
    let syn_start = Instant::now();
    let mut syn_spans = 0usize;
    for _ in 0..1_000 {
        let (spans, _) = highlight_line(LanguageId::Rust, syntax_sample, LexerState::default());
        syn_spans += spans.len();
    }
    let syntax_1k_lines_us = u64::try_from(syn_start.elapsed().as_micros()).unwrap_or(u64::MAX);
    debug_assert!(syn_spans > 1_000);

    let rss_kib = measure_current_process_rss_kib();

    let report = BaselineReport {
        app_name: "CreatingJ Studio".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        os: env::consts::OS.to_owned(),
        arch: env::consts::ARCH.to_owned(),
        ui_engine: "eframe 0.37 (egui + glow OpenGL reactive)".to_owned(),
        cold_init_us,
        mascot_decode_us,
        buffer_100k_viewport_us,
        buffer_1k_inserts_us,
        syntax_1k_lines_us,
        rss_kib,
        frame_budget_target_ms: 16,
        idle_repaint_mode: "event-driven (0% idle CPU)".to_owned(),
    };

    match serde_json::to_string_pretty(&report) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Falha ao serializar baseline: {err}");
            ExitCode::FAILURE
        }
    }
}
