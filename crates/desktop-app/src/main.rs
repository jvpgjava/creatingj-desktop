use creatingj_settings::StudioSettings;
use creatingj_telemetry::{BaselineReport, measure_current_process_rss_kib};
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

    let workspace_path = args.first().map(PathBuf::from);
    let settings = StudioSettings::default_workspace_layout();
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
        Box::new(move |_cc| Ok(Box::new(StudioShellApp::new(settings, workspace_path)))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Falha ao iniciar CreatingJ Studio: {err}");
            ExitCode::FAILURE
        }
    }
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
    let rss_kib = measure_current_process_rss_kib();

    let report = BaselineReport {
        app_name: "CreatingJ Studio".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        os: env::consts::OS.to_owned(),
        arch: env::consts::ARCH.to_owned(),
        ui_engine: "eframe 0.37 (egui + glow OpenGL reactive)".to_owned(),
        cold_init_us,
        mascot_decode_us,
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
