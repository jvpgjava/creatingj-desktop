use crate::design_system::{ds_panel_tab, ds_primary_button, ds_secondary_button};
use crate::to_color;
use creatingj_dev_suite::{
    AcceptanceCriterion, AcceptanceEvidencePack, AcceptanceStatus, ArchitectureMap, BookmarkItem,
    BrowserE2eReport, BrowserE2eStep, BrowserStepKind, DbConnection, DbEngine, DbTableInfo,
    DiscoveredRoute, DockerContainer, DockerImage, E2eFlowReport, E2eFlowStep, E2eStepKind,
    EnvDiffEntry, EnvEntryStatus, FreeDiffKind, GeneratedEvidenceResult, GitHubIssue, GitHubPr,
    GitHubRepoSlug, LocalPortEntry, LogAnalysisReport, LogSeverity, OsActionKind, OsTestReport,
    OsTestStep, OsWindowInfo, PerfTestConfig, PerfTestReport, QueryResult, RenamePreviewHit,
    TodoItem, UpdateCheckResult, DEFAULT_UPDATE_MANIFEST_URL, STUDIO_CURRENT_VERSION,
    analyze_logs_and_stacktraces, analyze_workspace_architecture, apply_symbol_rename,
    base64_decode, base64_encode, build_ai_code_review_prompt, build_ai_e2e_debug_prompt,
    build_ai_log_fix_prompt, build_ai_perf_analysis_prompt, build_ai_sql_prompt,
    capture_screen_png, check_for_updates, checkout_github_pr, compute_free_diff,
    criteria_from_browser_report, criteria_from_os_report, decode_jwt, detect_github_repo,
    detect_installed_browser, discover_code_routes, docker_compose_action,
    docker_container_action, docker_container_logs, download_and_launch_update, execute_query,
    explain_cron, export_perf_report_csv, export_perf_report_json, export_result_csv,
    export_result_json, fetch_github_issues, fetch_github_prs, format_unix_iso,
    generate_acceptance_evidence_pdf, has_docker_compose, is_sensitive_env_key,
    kill_process_by_pid, list_docker_containers, list_docker_images, list_local_ports,
    list_open_windows, list_tables, load_workspace_env_diff, new_uuid_v4, open_path_in_os,
    preview_symbol_rename, run_browser_e2e_suite, run_e2e_flow, run_os_test_steps,
    run_performance_test, save_workspace_env, scan_workspace_todos, sha256_hex, test_regex,
    unix_now_secs, url_decode, url_encode,
};
use creatingj_http_client::HttpMethod;
use creatingj_settings::ThemePalette;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Vec2, pos2, vec2,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DevSuiteSection {
    #[default]
    Database,
    DockerPorts,
    ArchMap,
    LogAnalyzer,
    DevTools,
    EnvQuality,
    ProE2e,
    Performance,
    Updater,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DevToolsSubTab {
    #[default]
    Jwt,
    Regex,
    Diff,
    Converters,
    Cron,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProSubTab {
    #[default]
    CodeRoutes,
    Rename,
    GitHub,
    E2e,
    BrowserE2e,
    OsTesting,
    EvidencePdf,
}

#[derive(Debug, Clone)]
pub enum DevSuiteAction {
    Notice(String),
    OpenFileAtLine(PathBuf, usize),
    SendAiPrompt(String),
    RefreshGit,
    TriggerAiCodeReview,
    ScanCodeRoutesToApiClient,
    SetEvidenceOutputDir(PathBuf),
}

enum DevSuiteWorkerMsg {
    DbTables(Result<Vec<DbTableInfo>, String>),
    DbQuery(Result<QueryResult, String>),
    DockerRefresh {
        containers: Result<Vec<DockerContainer>, String>,
        images: Result<Vec<DockerImage>, String>,
    },
    DockerAction(Result<String, String>),
    DockerLogs(Result<String, String>),
    Ports(Result<Vec<LocalPortEntry>, String>),
    KillPid(Result<String, String>),
    GitHubData {
        prs: Result<Vec<GitHubPr>, String>,
        issues: Result<Vec<GitHubIssue>, String>,
    },
    GitHubCheckout(Result<String, String>),
    E2eDone(E2eFlowReport),
    BrowserE2eDone(Result<BrowserE2eReport, String>),
    OsWindowsLoaded(Result<Vec<OsWindowInfo>, String>),
    OsTestDone(OsTestReport),
    OsScreenshotDone(Result<PathBuf, String>),
    PerfDone(Result<PerfTestReport, String>),
    EvidencePdfDone(Result<GeneratedEvidenceResult, String>),
    EvidenceCaptureDone {
        criterion_idx: usize,
        result: Result<PathBuf, String>,
    },
    UpdateCheck(Result<UpdateCheckResult, String>),
    UpdateDownload(Result<PathBuf, String>),
}

#[allow(clippy::struct_excessive_bools)]
pub struct DevSuiteState {
    pub workbench_open: bool,
    pub section: DevSuiteSection,
    pub busy: bool,
    rx: Option<Receiver<DevSuiteWorkerMsg>>,

    // 1. Database Client
    pub db_conn: DbConnection,
    pub db_tables: Vec<DbTableInfo>,
    pub db_sql: String,
    pub db_ai_goal: String,
    pub db_result: Option<QueryResult>,
    pub db_error: Option<String>,
    pub db_history: Vec<String>,

    // 2. Docker & Ports
    pub docker_containers: Vec<DockerContainer>,
    pub docker_images: Vec<DockerImage>,
    pub docker_logs: String,
    pub docker_error: Option<String>,
    pub local_ports: Vec<LocalPortEntry>,
    pub port_filter: String,

    // 3. Offline DevTools
    pub dt_tab: DevToolsSubTab,
    pub dt_jwt_input: String,
    pub dt_regex_pattern: String,
    pub dt_regex_input: String,
    pub dt_diff_left: String,
    pub dt_diff_right: String,
    pub dt_diff_json: bool,
    pub dt_conv_input: String,
    pub dt_conv_output: String,
    pub dt_timestamp_input: String,
    pub dt_cron_input: String,

    // 4. .env, TODOs & Bookmarks
    pub env_entries: Vec<EnvDiffEntry>,
    pub env_reveal_secrets: bool,
    pub env_new_key: String,
    pub env_new_val: String,
    pub todos: Vec<TodoItem>,
    pub todo_filter: String,
    pub bookmarks: Vec<BookmarkItem>,

    // 5. Pro IDE (Rename, GitHub PRs/Issues, Integrated E2E)
    pub pro_tab: ProSubTab,
    pub rename_old: String,
    pub rename_new: String,
    pub rename_hits: Vec<RenamePreviewHit>,
    pub gh_slug: Option<GitHubRepoSlug>,
    pub gh_token: String,
    pub gh_prs: Vec<GitHubPr>,
    pub gh_issues: Vec<GitHubIssue>,
    pub gh_error: Option<String>,
    pub e2e_steps: Vec<E2eFlowStep>,
    pub e2e_report: Option<E2eFlowReport>,
    pub browser_e2e_steps: Vec<BrowserE2eStep>,
    pub browser_e2e_headless: bool,
    pub browser_e2e_report: Option<BrowserE2eReport>,
    pub browser_e2e_error: Option<String>,
    pub os_allow_input: bool,
    pub os_windows: Vec<OsWindowInfo>,
    pub os_steps: Vec<OsTestStep>,
    pub os_report: Option<OsTestReport>,
    pub os_error: Option<String>,
    // 9. Performance / Load Tester (JMeter-like)
    pub perf_config: PerfTestConfig,
    pub perf_report: Option<PerfTestReport>,
    pub perf_error: Option<String>,
    pub perf_cancel: Option<Arc<AtomicBool>>,
    // 10. Acceptance Criteria Evidence PDF Pack
    pub evidence_pack: AcceptanceEvidencePack,
    pub evidence_result: Option<GeneratedEvidenceResult>,
    pub evidence_error: Option<String>,
    pub discovered_routes: Vec<DiscoveredRoute>,
    pub route_filter: String,
    // 6. Log & Stacktrace Analyzer
    pub log_input: String,
    pub log_only_workspace_frames: bool,
    pub log_report: Option<LogAnalysisReport>,
    // 7. Visual Architecture & Dependency Map
    pub arch_map: Option<ArchitectureMap>,
    pub arch_filter: String,
    pub arch_only_cycles: bool,
    pub arch_zoom: f32,
    pub arch_pan: Vec2,
    pub arch_hovered_node: Option<usize>,
    // 8. Native Auto-Updater
    pub update_url: String,
    pub update_result: Option<UpdateCheckResult>,
    pub update_error: Option<String>,
}

impl Default for DevSuiteState {
    fn default() -> Self {
        Self {
            workbench_open: false,
            section: DevSuiteSection::Database,
            busy: false,
            rx: None,
            db_conn: DbConnection::default(),
            db_tables: Vec::new(),
            db_sql: "SELECT version();".to_owned(),
            db_ai_goal: String::new(),
            db_result: None,
            db_error: None,
            db_history: Vec::new(),
            docker_containers: Vec::new(),
            docker_images: Vec::new(),
            docker_logs: String::new(),
            docker_error: None,
            local_ports: Vec::new(),
            port_filter: String::new(),
            dt_tab: DevToolsSubTab::Jwt,
            dt_jwt_input: String::new(),
            dt_regex_pattern: r"(\w+)@([\w.-]+)".to_owned(),
            dt_regex_input: "contato@creatingj.dev e dev@jgnx.com.br".to_owned(),
            dt_diff_left: "{\n  \"status\": \"ok\",\n  \"version\": 1\n}".to_owned(),
            dt_diff_right: "{\n  \"status\": \"ok\",\n  \"version\": 2\n}".to_owned(),
            dt_diff_json: true,
            dt_conv_input: "CreatingJ Studio".to_owned(),
            dt_conv_output: String::new(),
            dt_timestamp_input: unix_now_secs().to_string(),
            dt_cron_input: "*/5 * * * 1-5".to_owned(),
            env_entries: Vec::new(),
            env_reveal_secrets: false,
            env_new_key: String::new(),
            env_new_val: String::new(),
            todos: Vec::new(),
            todo_filter: String::new(),
            bookmarks: Vec::new(),
            pro_tab: ProSubTab::CodeRoutes,
            rename_old: String::new(),
            rename_new: String::new(),
            rename_hits: Vec::new(),
            gh_slug: None,
            gh_token: String::new(),
            gh_prs: Vec::new(),
            gh_issues: Vec::new(),
            gh_error: None,
            e2e_steps: vec![E2eFlowStep::default()],
            e2e_report: None,
            browser_e2e_steps: vec![
                BrowserE2eStep::default(),
                BrowserE2eStep {
                    name: "Capturar tela inicial".to_owned(),
                    kind: BrowserStepKind::Screenshot,
                    locator_or_target: String::new(),
                    value: "home".to_owned(),
                    timeout_ms: 5_000,
                },
            ],
            browser_e2e_headless: true,
            browser_e2e_report: None,
            browser_e2e_error: None,
            os_allow_input: false,
            os_windows: Vec::new(),
            os_steps: vec![OsTestStep::default()],
            os_report: None,
            os_error: None,
            perf_config: PerfTestConfig::default(),
            perf_report: None,
            perf_error: None,
            perf_cancel: None,
            evidence_pack: AcceptanceEvidencePack::default(),
            evidence_result: None,
            evidence_error: None,
            discovered_routes: Vec::new(),
            route_filter: String::new(),
            log_input: String::new(),
            log_only_workspace_frames: false,
            log_report: None,
            arch_map: None,
            arch_filter: String::new(),
            arch_only_cycles: false,
            arch_zoom: 1.0,
            arch_pan: Vec2::ZERO,
            arch_hovered_node: None,
            update_url: DEFAULT_UPDATE_MANIFEST_URL.to_owned(),
            update_result: None,
            update_error: None,
        }
    }
}

impl DevSuiteState {
    pub fn refresh_workspace_metadata(&mut self, root: &Path) {
        self.env_entries = load_workspace_env_diff(root);
        self.todos = scan_workspace_todos(root);
        self.gh_slug = detect_github_repo(root);
    }

    pub fn add_bookmark(&mut self, path: PathBuf, rel_path: String, line: usize, label: String) {
        if !self
            .bookmarks
            .iter()
            .any(|b| b.path == path && b.line == line)
        {
            self.bookmarks.push(BookmarkItem {
                path,
                rel_path,
                line,
                label,
            });
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn poll(&mut self) -> Option<DevSuiteAction> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(msg) => {
                self.rx = None;
                self.busy = false;
                match msg {
                    DevSuiteWorkerMsg::DbTables(Ok(tables)) => {
                        let n = tables.len();
                        self.db_tables = tables;
                        self.db_error = None;
                        Some(DevSuiteAction::Notice(format!(
                            "Banco conectado: {n} tabela(s)/chave(s) encontradas."
                        )))
                    }
                    DevSuiteWorkerMsg::DbTables(Err(err)) => {
                        self.db_error = Some(err.clone());
                        Some(DevSuiteAction::Notice(format!("Erro DB: {err}")))
                    }
                    DevSuiteWorkerMsg::DbQuery(Ok(res)) => {
                        let msg = format!("{} ({} ms)", res.notice, res.elapsed_ms);
                        self.db_result = Some(res);
                        self.db_error = None;
                        Some(DevSuiteAction::Notice(msg))
                    }
                    DevSuiteWorkerMsg::DbQuery(Err(err)) => {
                        self.db_error = Some(err.clone());
                        Some(DevSuiteAction::Notice(format!("Erro SQL: {err}")))
                    }
                    DevSuiteWorkerMsg::DockerRefresh { containers, images } => {
                        match containers {
                            Ok(c) => {
                                self.docker_containers = c;
                                self.docker_error = None;
                            }
                            Err(e) => self.docker_error = Some(e),
                        }
                        if let Ok(im) = images {
                            self.docker_images = im;
                        }
                        Some(DevSuiteAction::Notice(format!(
                            "Docker: {} container(s), {} imagem(ns).",
                            self.docker_containers.len(),
                            self.docker_images.len()
                        )))
                    }
                    DevSuiteWorkerMsg::DockerAction(res) => match res {
                        Ok(m) => Some(DevSuiteAction::Notice(m)),
                        Err(e) => {
                            self.docker_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro Docker: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::DockerLogs(res) => match res {
                        Ok(logs) => {
                            self.docker_logs = logs;
                            Some(DevSuiteAction::Notice("Logs do container atualizados.".to_owned()))
                        }
                        Err(e) => Some(DevSuiteAction::Notice(format!("Erro logs: {e}"))),
                    },
                    DevSuiteWorkerMsg::Ports(res) => match res {
                        Ok(list) => {
                            let n = list.len();
                            self.local_ports = list;
                            Some(DevSuiteAction::Notice(format!(
                                "{n} porta(s) TCP em escuta encontradas."
                            )))
                        }
                        Err(e) => Some(DevSuiteAction::Notice(format!("Erro portas: {e}"))),
                    },
                    DevSuiteWorkerMsg::KillPid(res) => match res {
                        Ok(m) => Some(DevSuiteAction::Notice(m)),
                        Err(e) => Some(DevSuiteAction::Notice(format!("Erro ao encerrar PID: {e}"))),
                    },
                    DevSuiteWorkerMsg::GitHubData { prs, issues } => {
                        match prs {
                            Ok(list) => {
                                self.gh_prs = list;
                                self.gh_error = None;
                            }
                            Err(e) => self.gh_error = Some(e),
                        }
                        if let Ok(list) = issues {
                            self.gh_issues = list;
                        }
                        Some(DevSuiteAction::Notice(format!(
                            "GitHub: {} PR(s), {} Issue(s).",
                            self.gh_prs.len(),
                            self.gh_issues.len()
                        )))
                    }
                    DevSuiteWorkerMsg::GitHubCheckout(res) => match res {
                        Ok(m) => {
                            let _ = m;
                            Some(DevSuiteAction::RefreshGit)
                        }
                        Err(e) => Some(DevSuiteAction::Notice(format!("Erro checkout PR: {e}"))),
                    },
                    DevSuiteWorkerMsg::E2eDone(report) => {
                        let ok = report.results.iter().filter(|r| r.passed).count();
                        let total = report.results.len();
                        let ms = report.total_ms;
                        self.e2e_report = Some(report);
                        Some(DevSuiteAction::Notice(format!(
                            "Fluxo E2E concluído: {ok}/{total} passos OK ({ms} ms)."
                        )))
                    }
                    DevSuiteWorkerMsg::BrowserE2eDone(res) => match res {
                        Ok(report) => {
                            let ok = report.passed_count();
                            let total = report.traces.len();
                            let ms = report.total_ms;
                            self.browser_e2e_report = Some(report);
                            self.browser_e2e_error = None;
                            Some(DevSuiteAction::Notice(format!(
                                "Browser E2E (CDP): {ok}/{total} passos OK ({ms} ms)."
                            )))
                        }
                        Err(e) => {
                            self.browser_e2e_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro Browser E2E: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::OsWindowsLoaded(res) => match res {
                        Ok(wins) => {
                            let n = wins.len();
                            self.os_windows = wins;
                            self.os_error = None;
                            Some(DevSuiteAction::Notice(format!(
                                "{n} janela(s) ativa(s) no PC listadas."
                            )))
                        }
                        Err(e) => {
                            self.os_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro listar janelas: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::OsTestDone(report) => {
                        let ok = report.results.iter().filter(|r| r.passed).count();
                        let total = report.results.len();
                        let ms = report.total_ms;
                        self.os_report = Some(report);
                        self.os_error = None;
                        Some(DevSuiteAction::Notice(format!(
                            "Testes PC/SO concluídos: {ok}/{total} OK ({ms} ms)."
                        )))
                    }
                    DevSuiteWorkerMsg::OsScreenshotDone(res) => match res {
                        Ok(p) => Some(DevSuiteAction::Notice(format!(
                            "Screenshot da tela salvo em {}",
                            p.display()
                        ))),
                        Err(e) => {
                            self.os_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro screenshot PC: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::PerfDone(res) => {
                        self.perf_cancel = None;
                        match res {
                            Ok(report) => {
                                let msg = format!(
                                    "Carga concluída: {:.1} req/s · P95 {:.1} ms · Erros {:.2}% ({})",
                                    report.rps,
                                    report.p95_ms,
                                    report.error_rate_pct,
                                    if report.sla_passed {
                                        "SLA OK"
                                    } else {
                                        "SLA FALHOU"
                                    }
                                );
                                self.perf_report = Some(report);
                                self.perf_error = None;
                                Some(DevSuiteAction::Notice(msg))
                            }
                            Err(e) => {
                                self.perf_error = Some(e.clone());
                                Some(DevSuiteAction::Notice(format!("Erro Performance: {e}")))
                            }
                        }
                    }
                    DevSuiteWorkerMsg::EvidencePdfDone(res) => match res {
                        Ok(generated) => {
                            let msg = format!(
                                "PDF de evidências gerado ({}/{} OK, {} print(s)): {}",
                                generated.passed_criteria,
                                generated.total_criteria,
                                generated.copied_screenshots,
                                generated.pdf_path.display()
                            );
                            self.evidence_result = Some(generated);
                            self.evidence_error = None;
                            Some(DevSuiteAction::Notice(msg))
                        }
                        Err(e) => {
                            self.evidence_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro ao gerar PDF: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::EvidenceCaptureDone {
                        criterion_idx,
                        result,
                    } => match result {
                        Ok(path) => {
                            if let Some(c) = self.evidence_pack.criteria.get_mut(criterion_idx) {
                                c.screenshot_path = Some(path.clone());
                            }
                            self.evidence_error = None;
                            Some(DevSuiteAction::Notice(format!(
                                "Print capturado para critério #{}: {}",
                                criterion_idx + 1,
                                path.display()
                            )))
                        }
                        Err(e) => {
                            self.evidence_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro captura print: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::UpdateCheck(res) => match res {
                        Ok(info) => {
                            let msg = if info.update_available {
                                format!(
                                    "Nova versão disponível: v{} (atual v{})!",
                                    info.latest_version, info.current_version
                                )
                            } else {
                                format!("CreatingJ Studio já está atualizado (v{}).", info.current_version)
                            };
                            self.update_result = Some(info);
                            self.update_error = None;
                            Some(DevSuiteAction::Notice(msg))
                        }
                        Err(e) => {
                            self.update_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Atualizador: {e}")))
                        }
                    },
                    DevSuiteWorkerMsg::UpdateDownload(res) => match res {
                        Ok(path) => Some(DevSuiteAction::Notice(format!(
                            "Instalador iniciado a partir de {}",
                            path.display()
                        ))),
                        Err(e) => {
                            self.update_error = Some(e.clone());
                            Some(DevSuiteAction::Notice(format!("Erro ao atualizar: {e}")))
                        }
                    },
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    fn spawn_job<F>(&mut self, ctx: egui::Context, job: F)
    where
        F: FnOnce() -> DevSuiteWorkerMsg + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let msg = job();
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }
}

/// Renders the Database sidebar (connection manager + discovered tables tree).
#[allow(clippy::too_many_lines)]
pub fn render_database_sidebar(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    palette: ThemePalette,
) -> Option<DevSuiteAction> {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("BANCO DE DADOS")
                .small()
                .strong()
                .color(to_color(palette.accent)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Abrir SQL").clicked() {
                state.section = DevSuiteSection::Database;
                state.workbench_open = true;
            }
        });
    });
    ui.add_space(4.0);

    egui::ComboBox::from_id_salt("cj_db_engine_combo")
        .width(ui.available_width())
        .selected_text(state.db_conn.engine.label())
        .show_ui(ui, |ui| {
            for eng in DbEngine::ALL {
                if ui
                    .selectable_label(state.db_conn.engine == eng, eng.label())
                    .clicked()
                {
                    state.db_conn.engine = eng;
                    state.db_conn.port = eng.default_port();
                    state.db_sql = match eng {
                        DbEngine::PostgreSql => "SELECT version();".to_owned(),
                        DbEngine::Sqlite => "SELECT name FROM sqlite_master WHERE type='table';".to_owned(),
                        DbEngine::Redis => "PING".to_owned(),
                        DbEngine::MySql => "SELECT VERSION();".to_owned(),
                    };
                }
            }
        });

    ui.add_space(4.0);
    if state.db_conn.engine == DbEngine::Sqlite {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut state.db_conn.sqlite_path)
                    .desired_width((ui.available_width() - 62.0).max(90.0))
                    .hint_text("arquivo.sqlite3 / .db"),
            );
            if ui.small_button("Abrir...").clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .add_filter("SQLite", &["db", "sqlite", "sqlite3"])
                    .pick_file()
            {
                state.db_conn.sqlite_path = p.display().to_string();
            }
        });
    } else {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut state.db_conn.host)
                    .desired_width((ui.available_width() - 62.0).max(90.0))
                    .hint_text("127.0.0.1"),
            );
            let mut port = state.db_conn.port;
            if ui.add(egui::DragValue::new(&mut port).range(1..=65535)).changed() {
                state.db_conn.port = port;
            }
        });
        if state.db_conn.engine != DbEngine::Redis {
            ui.add(
                TextEdit::singleline(&mut state.db_conn.database)
                    .desired_width(ui.available_width())
                    .hint_text("database"),
            );
            ui.add(
                TextEdit::singleline(&mut state.db_conn.username)
                    .desired_width(ui.available_width())
                    .hint_text("usuário"),
            );
        }
        ui.add(
            TextEdit::singleline(&mut state.db_conn.password)
                .password(true)
                .desired_width(ui.available_width())
                .hint_text("senha (somente em memória)"),
        );
    }

    ui.add_space(4.0);
    if ds_primary_button(
        ui,
        if state.busy {
            "Conectando..."
        } else {
            "Conectar e Listar Tabelas"
        },
        !state.busy,
        true,
        palette,
    )
    .clicked()
    {
        state.section = DevSuiteSection::Database;
        state.workbench_open = true;
        let conn = state.db_conn.clone();
        state.spawn_job(ui.ctx().clone(), move || {
            DevSuiteWorkerMsg::DbTables(list_tables(&conn))
        });
    }

    ui.add_space(6.0);
    ui.separator();
    ui.label(
        RichText::new(format!("Tabelas / Chaves ({})", state.db_tables.len()))
            .small()
            .strong()
            .color(to_color(palette.text_muted)),
    );

    let mut run_table_sql: Option<String> = None;
    ScrollArea::vertical()
        .id_salt("cj_db_tables_scroll")
        .show(ui, |ui| {
            if state.db_tables.is_empty() {
                ui.label(
                    RichText::new("Conecte acima para explorar tabelas e executar queries.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }
            for tbl in &state.db_tables {
                let lbl = if tbl.schema.is_empty() || tbl.schema == "main" {
                    tbl.name.clone()
                } else {
                    format!("{}.{}", tbl.schema, tbl.name)
                };
                if ui
                    .selectable_label(false, RichText::new(&lbl).monospace().small())
                    .on_hover_text(format!("{} — clique para consultar", tbl.kind))
                    .clicked()
                {
                    run_table_sql = Some(match state.db_conn.engine {
                        DbEngine::Redis => format!("GET {}", tbl.name),
                        _ => format!("SELECT * FROM {lbl} LIMIT 50;"),
                    });
                }
            }
        });

    if let Some(sql) = run_table_sql {
        state.db_sql = sql;
        state.section = DevSuiteSection::Database;
        state.workbench_open = true;
    }
    None
}

/// Renders the `DevSuite` left sidebar (quick launcher across Docker/Ports, `DevTools`, `.env`/TODOs, Pro/E2E).
#[allow(clippy::too_many_lines)]
pub fn render_dev_suite_sidebar(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<DevSuiteAction> {
    let mut action = None;

    ui.label(
        RichText::new("DEV SUITE")
            .small()
            .strong()
            .color(to_color(palette.accent)),
    );
    ui.add_space(4.0);

    for (sec, title, desc) in [
        (
            DevSuiteSection::Database,
            "Banco de Dados",
            "PostgreSQL, SQLite, Redis, MySQL",
        ),
        (
            DevSuiteSection::DockerPorts,
            "Docker & Portas",
            "Containers, Compose e matar PID",
        ),
        (
            DevSuiteSection::ArchMap,
            "Mapa de Arquitetura",
            "Grafo interativo de módulos e ciclos",
        ),
        (
            DevSuiteSection::LogAnalyzer,
            "Logs & Stacktraces",
            "Agrupa erros + clique-para-o-código + IA",
        ),
        (
            DevSuiteSection::DevTools,
            "DevTools Offline",
            "JWT, Regex, Diff, Cron, Base64/Hash",
        ),
        (
            DevSuiteSection::EnvQuality,
            ".env, TODOs & Review",
            "Diff .env, TODOs, Bookmarks, IA Review",
        ),
        (
            DevSuiteSection::ProE2e,
            "Pro IDE & E2E",
            "Rotas, Browser E2E (CDP), PC/SO, PRs",
        ),
        (
            DevSuiteSection::Performance,
            "Performance (JMeter)",
            "Carga multi-VU, RPS, P95/P99, SLA",
        ),
        (
            DevSuiteSection::Updater,
            "Atualizações",
            "Auto-Updater nativo do CreatingJ",
        ),
    ] {
        let active = state.workbench_open && state.section == sec;
        let fill = if active {
            to_color(palette.bg_elevated)
        } else {
            to_color(palette.bg_panel)
        };
        Frame::new()
            .fill(fill)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 6))
            .stroke(Stroke::new(
                1.0,
                if active {
                    to_color(palette.accent)
                } else {
                    to_color(palette.border)
                },
            ))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ui
                    .selectable_label(active, RichText::new(title).strong().small())
                    .clicked()
                {
                    state.section = sec;
                    state.workbench_open = true;
                    if sec == DevSuiteSection::EnvQuality
                        && let Some(root) = workspace_root
                    {
                        state.refresh_workspace_metadata(root);
                    }
                }
                ui.label(
                    RichText::new(desc)
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            });
        ui.add_space(4.0);
    }

    ui.add_space(6.0);
    ui.separator();
    if ds_secondary_button(ui, "AI Code Review do Diff", true, palette).clicked() {
        action = Some(DevSuiteAction::TriggerAiCodeReview);
    }

    action
}

/// Renders the `DevSuite` full workbench inside the Central Island.
pub fn render_dev_suite_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    evidence_output_dir: &Path,
    current_file: Option<(&Path, usize)>,
    palette: ThemePalette,
) -> Option<DevSuiteAction> {
    let mut action = None;

    Frame::new()
        .fill(to_color(palette.bg_panel))
        .inner_margin(Margin::symmetric(8, 4))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (sec, lbl) in [
                    (DevSuiteSection::Database, "Banco"),
                    (DevSuiteSection::DockerPorts, "Docker/Portas"),
                    (DevSuiteSection::ArchMap, "Arquitetura"),
                    (DevSuiteSection::LogAnalyzer, "Logs"),
                    (DevSuiteSection::DevTools, "DevTools"),
                    (DevSuiteSection::EnvQuality, ".env/TODOs"),
                    (DevSuiteSection::ProE2e, "E2E/Browser/PC"),
                    (DevSuiteSection::Performance, "Perf (JMeter)"),
                    (DevSuiteSection::Updater, "Atualizar"),
                ] {
                    if ds_panel_tab(ui, state.section == sec, lbl, palette).clicked() {
                        state.section = sec;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Voltar ao Editor").clicked() {
                        state.workbench_open = false;
                    }
                });
            });
        });

    ui.add_space(6.0);
    match state.section {
        DevSuiteSection::Database => render_database_workbench(ui, state, palette, &mut action),
        DevSuiteSection::DockerPorts => {
            render_docker_ports_workbench(ui, state, workspace_root, palette);
        }
        DevSuiteSection::ArchMap => {
            render_arch_map_workbench(ui, state, workspace_root, palette, &mut action);
        }
        DevSuiteSection::LogAnalyzer => {
            render_log_analyzer_workbench(ui, state, workspace_root, palette, &mut action);
        }
        DevSuiteSection::DevTools => render_devtools_workbench(ui, state, palette, &mut action),
        DevSuiteSection::EnvQuality => {
            render_env_quality_workbench(ui, state, workspace_root, current_file, palette, &mut action);
        }
        DevSuiteSection::ProE2e => {
            render_pro_e2e_workbench(
                ui,
                state,
                workspace_root,
                evidence_output_dir,
                palette,
                &mut action,
            );
        }
        DevSuiteSection::Performance => {
            render_performance_workbench(ui, state, palette, &mut action);
        }
        DevSuiteSection::Updater => {
            render_updater_workbench(ui, state, palette);
        }
    }

    action
}

// ---------------------------------------------------------------------------
// 1. Database Workbench
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_database_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    let mut run_sql = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} · {}:{} / {}",
                state.db_conn.engine.label(),
                state.db_conn.host,
                state.db_conn.port,
                if state.db_conn.engine == DbEngine::Sqlite {
                    state.db_conn.sqlite_path.as_str()
                } else {
                    state.db_conn.database.as_str()
                }
            ))
            .small()
            .strong()
            .color(to_color(palette.accent)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ds_primary_button(
                ui,
                if state.busy { "Executando..." } else { "Executar (Ctrl+Enter)" },
                !state.busy,
                false,
                palette,
            )
            .clicked()
            {
                run_sql = true;
            }
            if let Some(res) = &state.db_result {
                if ui.small_button("Exportar CSV").clicked()
                    && let Some(dest) = rfd::FileDialog::new()
                        .set_file_name("query-result.csv")
                        .add_filter("CSV", &["csv"])
                        .save_file()
                {
                    let csv = export_result_csv(res);
                    *action = Some(DevSuiteAction::Notice(match fs::write(&dest, csv) {
                        Ok(()) => format!("CSV salvo em {}", dest.display()),
                        Err(e) => format!("Erro CSV: {e}"),
                    }));
                }
                if ui.small_button("Exportar JSON").clicked()
                    && let Some(dest) = rfd::FileDialog::new()
                        .set_file_name("query-result.json")
                        .add_filter("JSON", &["json"])
                        .save_file()
                {
                    let json = export_result_json(res);
                    *action = Some(DevSuiteAction::Notice(match fs::write(&dest, json) {
                        Ok(()) => format!("JSON salvo em {}", dest.display()),
                        Err(e) => format!("Erro JSON: {e}"),
                    }));
                }
            }
        });
    });

    ui.add_space(4.0);
    let editor_resp = ui.add(
        TextEdit::multiline(&mut state.db_sql)
            .code_editor()
            .desired_rows(6)
            .desired_width(ui.available_width())
            .hint_text("Escreva sua query SQL ou comando Redis... (Ctrl+Enter para executar)"),
    );
    if editor_resp.has_focus()
        && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter))
    {
        run_sql = true;
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.db_ai_goal)
                .desired_width((ui.available_width() - 185.0).max(160.0))
                .hint_text("Descreva o que quer em linguagem natural ou peça otimização com IA..."),
        );
        if ds_secondary_button(ui, "Gerar / Otimizar SQL (IA)", true, palette).clicked() {
            let goal = if state.db_ai_goal.trim().is_empty() {
                "Otimize esta query e sugira índices adequados."
            } else {
                state.db_ai_goal.trim()
            };
            let prompt = build_ai_sql_prompt(
                state.db_conn.engine,
                &state.db_tables,
                &state.db_sql,
                goal,
            );
            *action = Some(DevSuiteAction::SendAiPrompt(prompt));
        }
    });

    if run_sql && !state.busy {
        let sql = state.db_sql.trim().to_owned();
        if !sql.is_empty() {
            state.db_history.insert(0, sql.clone());
            state.db_history.truncate(25);
            let conn = state.db_conn.clone();
            state.spawn_job(ui.ctx().clone(), move || {
                DevSuiteWorkerMsg::DbQuery(execute_query(&conn, &sql))
            });
        }
    }

    if let Some(err) = &state.db_error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }

    ui.add_space(6.0);
    ui.separator();

    if let Some(res) = &state.db_result {
        ui.label(
            RichText::new(format!("{} · {} ms", res.notice, res.elapsed_ms))
                .small()
                .strong()
                .color(to_color(palette.success)),
        );
        ui.add_space(4.0);
        ScrollArea::both()
            .id_salt("cj_db_result_grid")
            .show(ui, |ui| {
                egui::Grid::new("cj_db_grid")
                    .striped(true)
                    .min_col_width(80.0)
                    .show(ui, |ui| {
                        for col in &res.columns {
                            ui.label(
                                RichText::new(col)
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                        }
                        ui.end_row();
                        for row in res.rows.iter().take(400) {
                            for cell in row {
                                ui.label(RichText::new(cell).monospace().small());
                            }
                            ui.end_row();
                        }
                    });
            });
    } else {
        ui.label(
            RichText::new("Resultados aparecerão aqui. Suporta PostgreSQL nativo, SQLite, Redis e MySQL.")
                .small()
                .color(to_color(palette.text_muted)),
        );
    }
}

// ---------------------------------------------------------------------------
// 2. Docker, Compose & Local Ports Workbench
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_docker_ports_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) {
    ui.horizontal_wrapped(|ui| {
        if ds_primary_button(ui, "Atualizar Docker", !state.busy, false, palette).clicked() {
            state.spawn_job(ui.ctx().clone(), || DevSuiteWorkerMsg::DockerRefresh {
                containers: list_docker_containers(),
                images: list_docker_images(),
            });
        }
        if ds_secondary_button(ui, "Escanear Portas Locais", !state.busy, palette).clicked() {
            state.spawn_job(ui.ctx().clone(), || {
                DevSuiteWorkerMsg::Ports(list_local_ports())
            });
        }
        if let Some(root) = workspace_root
            && has_docker_compose(root)
        {
            ui.separator();
            if ui.small_button("Compose Up -d").clicked() {
                let r = root.to_path_buf();
                state.spawn_job(ui.ctx().clone(), move || {
                    DevSuiteWorkerMsg::DockerAction(docker_compose_action(&r, "up"))
                });
            }
            if ui.small_button("Compose Down").clicked() {
                let r = root.to_path_buf();
                state.spawn_job(ui.ctx().clone(), move || {
                    DevSuiteWorkerMsg::DockerAction(docker_compose_action(&r, "down"))
                });
            }
        }
    });

    if let Some(err) = &state.docker_error {
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    ui.add_space(6.0);

    let mut pending_docker_act: Option<(String, &'static str)> = None;
    let mut pending_logs_id: Option<String> = None;
    let mut pending_kill_pid: Option<u32> = None;

    ScrollArea::vertical()
        .id_salt("cj_docker_ports_scroll")
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "Containers Docker ({})",
                    state.docker_containers.len()
                ))
                .strong(),
            );
            if state.docker_containers.is_empty() {
                ui.label(
                    RichText::new("Clique em 'Atualizar Docker' para listar containers sob demanda (0% CPU em repouso).")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            }
            for c in &state.docker_containers {
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(6))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let col = if c.running {
                                to_color(palette.success)
                            } else {
                                to_color(palette.text_muted)
                            };
                            ui.label(RichText::new(if c.running { "● UP" } else { "○ STOP" }).small().strong().color(col));
                            ui.label(RichText::new(&c.name).strong());
                            ui.label(RichText::new(&c.image).monospace().small().color(to_color(palette.text_muted)));
                            if !c.ports.is_empty() {
                                ui.label(RichText::new(&c.ports).monospace().small().color(to_color(palette.accent)));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Logs").clicked() {
                                    pending_logs_id = Some(c.id.clone());
                                }
                                if ui.small_button("Restart").clicked() {
                                    pending_docker_act = Some((c.id.clone(), "restart"));
                                }
                                if c.running {
                                    if ui.small_button("Stop").clicked() {
                                        pending_docker_act = Some((c.id.clone(), "stop"));
                                    }
                                } else if ui.small_button("Start").clicked() {
                                    pending_docker_act = Some((c.id.clone(), "start"));
                                }
                            });
                        });
                    });
                ui.add_space(3.0);
            }

            if !state.docker_logs.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new("Logs do Container").small().strong());
                let mut logs = state.docker_logs.clone();
                ui.add(
                    TextEdit::multiline(&mut logs)
                        .code_editor()
                        .desired_rows(6)
                        .desired_width(ui.available_width())
                        .interactive(false),
                );
            }

            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Portas Locais em Escuta ({})", state.local_ports.len()))
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut state.port_filter)
                        .desired_width(170.0)
                        .hint_text("Filtrar porta (ex: 8080, node)..."),
                );
            });
            let pf = state.port_filter.trim().to_ascii_lowercase();
            for p in &state.local_ports {
                let port_s = p.port.to_string();
                if !pf.is_empty()
                    && !port_s.contains(&pf)
                    && !p.process_name.to_ascii_lowercase().contains(&pf)
                {
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(":{:<5}", p.port))
                            .monospace()
                            .strong()
                            .color(to_color(palette.accent)),
                    );
                    ui.label(RichText::new(&p.process_name).monospace().small());
                    ui.label(
                        RichText::new(format!("PID {} · {}", p.pid, p.address))
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                    if ui
                        .small_button(RichText::new("Matar PID").color(to_color(palette.danger)))
                        .clicked()
                    {
                        pending_kill_pid = Some(p.pid);
                    }
                });
            }
        });

    if let Some((id, act)) = pending_docker_act {
        state.spawn_job(ui.ctx().clone(), move || {
            DevSuiteWorkerMsg::DockerAction(docker_container_action(&id, act))
        });
    } else if let Some(id) = pending_logs_id {
        state.spawn_job(ui.ctx().clone(), move || {
            DevSuiteWorkerMsg::DockerLogs(docker_container_logs(&id, 150))
        });
    } else if let Some(pid) = pending_kill_pid {
        state.spawn_job(ui.ctx().clone(), move || {
            DevSuiteWorkerMsg::KillPid(kill_process_by_pid(pid))
        });
    }
}

// ---------------------------------------------------------------------------
// 3. Offline DevTools Workbench (JWT, Regex, Diff, Converters, Cron)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_devtools_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    ui.horizontal_wrapped(|ui| {
        for (tab, lbl) in [
            (DevToolsSubTab::Jwt, "JWT Inspector"),
            (DevToolsSubTab::Regex, "Regex Tester"),
            (DevToolsSubTab::Diff, "Diff JSON/Texto"),
            (DevToolsSubTab::Converters, "Base64 / URL / Hash / UUID / Epoch"),
            (DevToolsSubTab::Cron, "Explicador Cron"),
        ] {
            if ds_panel_tab(ui, state.dt_tab == tab, lbl, palette).clicked() {
                state.dt_tab = tab;
            }
        }
    });
    ui.separator();

    match state.dt_tab {
        DevToolsSubTab::Jwt => {
            ui.label(RichText::new("Cole um JWT (100% offline, nunca sai da sua máquina):").small());
            ui.add(
                TextEdit::multiline(&mut state.dt_jwt_input)
                    .code_editor()
                    .desired_rows(3)
                    .desired_width(ui.available_width())
                    .hint_text("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9..."),
            );
            if !state.dt_jwt_input.trim().is_empty() {
                match decode_jwt(&state.dt_jwt_input) {
                    Ok(mut dec) => {
                        let col = if dec.is_expired {
                            to_color(palette.danger)
                        } else {
                            to_color(palette.success)
                        };
                        ui.label(RichText::new(&dec.status_summary).strong().color(col));
                        ui.columns(2, |cols| {
                            cols[0].label(RichText::new("HEADER").small().strong());
                            cols[0].add(
                                TextEdit::multiline(&mut dec.header_pretty)
                                    .code_editor()
                                    .desired_rows(8)
                                    .desired_width(cols[0].available_width())
                                    .interactive(false),
                            );
                            cols[1].label(RichText::new("PAYLOAD").small().strong());
                            cols[1].add(
                                TextEdit::multiline(&mut dec.payload_pretty)
                                    .code_editor()
                                    .desired_rows(8)
                                    .desired_width(cols[1].available_width())
                                    .interactive(false),
                            );
                        });
                    }
                    Err(e) => {
                        ui.label(RichText::new(e).small().color(to_color(palette.danger)));
                    }
                }
            }
        }
        DevToolsSubTab::Regex => {
            ui.horizontal(|ui| {
                ui.label("Padrão:");
                ui.add(
                    TextEdit::singleline(&mut state.dt_regex_pattern)
                        .code_editor()
                        .desired_width(ui.available_width()),
                );
            });
            ui.add(
                TextEdit::multiline(&mut state.dt_regex_input)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(ui.available_width()),
            );
            ui.separator();
            match test_regex(&state.dt_regex_pattern, &state.dt_regex_input) {
                Ok(matches) => {
                    ui.label(
                        RichText::new(format!("{} correspondência(s):", matches.len()))
                            .small()
                            .strong()
                            .color(to_color(palette.success)),
                    );
                    ScrollArea::vertical().id_salt("cj_dt_regex").show(ui, |ui| {
                        for (i, m) in matches.iter().enumerate() {
                            let grp = if m.groups.is_empty() {
                                String::new()
                            } else {
                                format!("  grupos: {:?}", m.groups)
                            };
                            ui.label(
                                RichText::new(format!(
                                    "#{} [{}..{}] '{}'{}",
                                    i + 1,
                                    m.start,
                                    m.end,
                                    m.text,
                                    grp
                                ))
                                .monospace()
                                .small(),
                            );
                        }
                    });
                }
                Err(e) => {
                    ui.label(RichText::new(e).small().color(to_color(palette.danger)));
                }
            }
        }
        DevToolsSubTab::Diff => {
            ui.checkbox(&mut state.dt_diff_json, "Formatar JSON antes de comparar");
            ui.columns(2, |cols| {
                cols[0].label(RichText::new("Original (Esquerda)").small());
                cols[0].add(
                    TextEdit::multiline(&mut state.dt_diff_left)
                        .code_editor()
                        .desired_rows(6)
                        .desired_width(cols[0].available_width()),
                );
                cols[1].label(RichText::new("Novo (Direita)").small());
                cols[1].add(
                    TextEdit::multiline(&mut state.dt_diff_right)
                        .code_editor()
                        .desired_rows(6)
                        .desired_width(cols[1].available_width()),
                );
            });
            ui.separator();
            let rows = compute_free_diff(&state.dt_diff_left, &state.dt_diff_right, state.dt_diff_json);
            ScrollArea::vertical().id_salt("cj_dt_diff").show(ui, |ui| {
                for r in rows {
                    let (prefix, col) = match r.kind {
                        FreeDiffKind::Same => (" ", to_color(palette.text_muted)),
                        FreeDiffKind::Removed => ("-", to_color(palette.danger)),
                        FreeDiffKind::Added => ("+", to_color(palette.success)),
                    };
                    ui.label(
                        RichText::new(format!("{:>3} {prefix} {}", r.line_no, r.text))
                            .monospace()
                            .small()
                            .color(col),
                    );
                }
            });
        }
        DevToolsSubTab::Converters => {
            ui.label(RichText::new("Entrada:").small());
            ui.add(
                TextEdit::multiline(&mut state.dt_conv_input)
                    .code_editor()
                    .desired_rows(3)
                    .desired_width(ui.available_width()),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Base64 Encode").clicked() {
                    state.dt_conv_output = base64_encode(&state.dt_conv_input);
                }
                if ui.small_button("Base64 Decode").clicked() {
                    state.dt_conv_output = base64_decode(&state.dt_conv_input)
                        .unwrap_or_else(|e| format!("Erro: {e}"));
                }
                if ui.small_button("URL Encode").clicked() {
                    state.dt_conv_output = url_encode(&state.dt_conv_input);
                }
                if ui.small_button("URL Decode").clicked() {
                    state.dt_conv_output = url_decode(&state.dt_conv_input);
                }
                if ui.small_button("SHA-256").clicked() {
                    state.dt_conv_output = sha256_hex(&state.dt_conv_input);
                }
                if ui.small_button("Gerar UUID v4").clicked() {
                    state.dt_conv_output = new_uuid_v4();
                }
                if ui.small_button("Copiar Saída").clicked() {
                    ui.ctx().copy_text(state.dt_conv_output.clone());
                    *action = Some(DevSuiteAction::Notice("Saída copiada!".to_owned()));
                }
            });
            ui.add(
                TextEdit::multiline(&mut state.dt_conv_output)
                    .code_editor()
                    .desired_rows(3)
                    .desired_width(ui.available_width()),
            );
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Unix Epoch:");
                ui.add(TextEdit::singleline(&mut state.dt_timestamp_input).desired_width(130.0));
                if ui.small_button("Agora").clicked() {
                    state.dt_timestamp_input = unix_now_secs().to_string();
                }
                if let Ok(sec) = state.dt_timestamp_input.trim().parse::<u64>() {
                    ui.label(
                        RichText::new(format!("UTC: {}", format_unix_iso(sec)))
                            .monospace()
                            .color(to_color(palette.accent)),
                    );
                }
            });
        }
        DevToolsSubTab::Cron => {
            ui.horizontal(|ui| {
                ui.label("Expressão Cron (5 campos):");
                ui.add(
                    TextEdit::singleline(&mut state.dt_cron_input)
                        .code_editor()
                        .desired_width(220.0),
                );
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(explain_cron(&state.dt_cron_input))
                    .strong()
                    .color(to_color(palette.accent)),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 4. .env vs .env.example, TODO Explorer, Bookmarks & AI Review
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_env_quality_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    current_file: Option<(&Path, usize)>,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    ui.horizontal_wrapped(|ui| {
        if ds_primary_button(ui, "Recarregar .env & TODOs", workspace_root.is_some(), false, palette)
            .clicked()
            && let Some(root) = workspace_root
        {
            state.refresh_workspace_metadata(root);
        }
        if ds_secondary_button(ui, "Salvar .env", workspace_root.is_some(), palette).clicked()
            && let Some(root) = workspace_root
        {
            match save_workspace_env(root, &state.env_entries) {
                Ok(p) => {
                    state.env_entries = load_workspace_env_diff(root);
                    *action = Some(DevSuiteAction::Notice(format!("Salvo em {}", p.display())));
                }
                Err(e) => *action = Some(DevSuiteAction::Notice(e)),
            }
        }
        ui.checkbox(&mut state.env_reveal_secrets, "Revelar segredos");
        if ds_secondary_button(ui, "AI Code Review do Diff", true, palette).clicked() {
            *action = Some(DevSuiteAction::TriggerAiCodeReview);
        }
        if let Some((path, line)) = current_file
            && ui.small_button("+ Bookmark na Linha Atual").clicked()
        {
            let rel = workspace_root
                .and_then(|r| path.strip_prefix(r).ok())
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            state.add_bookmark(
                path.to_path_buf(),
                rel.clone(),
                line,
                format!("{rel}:{line}"),
            );
            *action = Some(DevSuiteAction::Notice(format!("Bookmark salvo em {rel}:{line}")));
        }
    });

    ui.separator();
    ScrollArea::vertical()
        .id_salt("cj_env_quality_scroll")
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "Editor Visual .env vs .env.example ({} chaves)",
                    state.env_entries.len()
                ))
                .strong(),
            );
            for entry in &mut state.env_entries {
                ui.horizontal(|ui| {
                    let (badge, col) = match entry.status {
                        EnvEntryStatus::Synced => ("OK", to_color(palette.success)),
                        EnvEntryStatus::MissingInEnv => ("FALTANDO", to_color(palette.danger)),
                        EnvEntryStatus::ExtraInEnv => ("EXTRA", to_color(palette.accent)),
                        EnvEntryStatus::EmptyValue => ("VAZIO", to_color(palette.accent_secondary)),
                    };
                    ui.label(RichText::new(format!("{badge:<8}")).monospace().small().strong().color(col));
                    ui.label(RichText::new(&entry.key).monospace().small().strong());
                    ui.add(
                        TextEdit::singleline(&mut entry.value)
                            .password(entry.sensitive && !state.env_reveal_secrets)
                            .desired_width(220.0)
                            .hint_text(if entry.example_value.is_empty() {
                                "valor..."
                            } else {
                                entry.example_value.as_str()
                            }),
                    );
                });
            }
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut state.env_new_key)
                        .desired_width(150.0)
                        .hint_text("NOVA_CHAVE"),
                );
                ui.add(
                    TextEdit::singleline(&mut state.env_new_val)
                        .desired_width(180.0)
                        .hint_text("valor"),
                );
                if ui.small_button("+ Adicionar").clicked() && !state.env_new_key.trim().is_empty() {
                    let k = state.env_new_key.trim().to_owned();
                    let sensitive = is_sensitive_env_key(&k);
                    state.env_entries.push(EnvDiffEntry {
                        key: k,
                        value: state.env_new_val.trim().to_owned(),
                        example_value: String::new(),
                        status: EnvEntryStatus::ExtraInEnv,
                        sensitive,
                    });
                    state.env_new_key.clear();
                    state.env_new_val.clear();
                }
            });

            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Explorador TODO / FIXME ({})", state.todos.len()))
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut state.todo_filter)
                        .desired_width(170.0)
                        .hint_text("Filtrar TODOs..."),
                );
            });
            let tf = state.todo_filter.trim().to_ascii_lowercase();
            for item in &state.todos {
                if !tf.is_empty()
                    && !item.text.to_ascii_lowercase().contains(&tf)
                    && !item.rel_path.to_ascii_lowercase().contains(&tf)
                    && !item.tag.to_ascii_lowercase().contains(&tf)
                {
                    continue;
                }
                let tag_col = match item.tag.as_str() {
                    "FIXME" | "BUG" => to_color(palette.danger),
                    "HACK" => to_color(palette.accent_secondary),
                    _ => to_color(palette.accent),
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&item.tag).monospace().small().strong().color(tag_col));
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(format!("{}:{} — {}", item.rel_path, item.line, item.text))
                                .small(),
                        )
                        .clicked()
                    {
                        *action = Some(DevSuiteAction::OpenFileAtLine(item.path.clone(), item.line));
                    }
                });
            }

            if !state.bookmarks.is_empty() {
                ui.add_space(10.0);
                ui.separator();
                ui.label(RichText::new(format!("Bookmarks ({})", state.bookmarks.len())).strong());
                let mut remove_idx = None;
                for (i, bm) in state.bookmarks.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(false, RichText::new(&bm.label).monospace().small())
                            .clicked()
                        {
                            *action =
                                Some(DevSuiteAction::OpenFileAtLine(bm.path.clone(), bm.line));
                        }
                        if ui.small_button("×").clicked() {
                            remove_idx = Some(i);
                        }
                    });
                }
                if let Some(i) = remove_idx {
                    state.bookmarks.remove(i);
                }
            }
        });
}

// ---------------------------------------------------------------------------
// 5. Pro IDE & Integrated E2E Workbench (Rename, GitHub PRs/Issues, E2E)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_pro_e2e_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    evidence_output_dir: &Path,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    ui.horizontal_wrapped(|ui| {
        for (tab, lbl) in [
            (ProSubTab::CodeRoutes, "Rotas do Código → API"),
            (ProSubTab::Rename, "Rename Symbol (Projeto)"),
            (ProSubTab::GitHub, "GitHub PRs & Issues"),
            (ProSubTab::E2e, "E2E API / CLI"),
            (ProSubTab::BrowserE2e, "Browser E2E (Playwright)"),
            (ProSubTab::OsTesting, "Testes PC / SO"),
            (ProSubTab::EvidencePdf, "Evidências (PDF)"),
        ] {
            if ds_panel_tab(ui, state.pro_tab == tab, lbl, palette).clicked() {
                state.pro_tab = tab;
            }
        }
    });
    ui.separator();

    match state.pro_tab {
        ProSubTab::CodeRoutes => {
            ui.horizontal_wrapped(|ui| {
                if ds_primary_button(
                    ui,
                    "Escanear Rotas do Workspace",
                    workspace_root.is_some(),
                    false,
                    palette,
                )
                .clicked()
                    && let Some(root) = workspace_root
                {
                    state.discovered_routes = discover_code_routes(root);
                    *action = Some(DevSuiteAction::Notice(format!(
                        "{} rota(s) detectadas no código.",
                        state.discovered_routes.len()
                    )));
                }
                if ds_secondary_button(
                    ui,
                    "Enviar Todas p/ API Client",
                    workspace_root.is_some(),
                    palette,
                )
                .clicked()
                {
                    *action = Some(DevSuiteAction::ScanCodeRoutesToApiClient);
                }
                ui.add(
                    TextEdit::singleline(&mut state.route_filter)
                        .desired_width(170.0)
                        .hint_text("Filtrar rota ou framework..."),
                );
            });
            ui.add_space(4.0);
            let rf = state.route_filter.trim().to_ascii_lowercase();
            ScrollArea::vertical()
                .id_salt("cj_discovered_routes_scroll")
                .show(ui, |ui| {
                    if state.discovered_routes.is_empty() {
                        ui.label(
                            RichText::new(
                                "Detecta automaticamente rotas em Spring Boot, JAX-RS, Django/DRF, FastAPI, Flask, Express, Fastify, NestJS, Next.js, SvelteKit, Nuxt, Axum, Actix-Web, Rocket, Go (Gin/Echo/Fiber/Chi/net/http), ASP.NET Core, Laravel, Symfony, Rails e Phoenix.",
                            )
                            .small()
                            .color(to_color(palette.text_muted)),
                        );
                        return;
                    }
                    for r in &state.discovered_routes {
                        if !rf.is_empty()
                            && !r.path.to_ascii_lowercase().contains(&rf)
                            && !r.framework.to_ascii_lowercase().contains(&rf)
                            && !r.method.as_str().to_ascii_lowercase().contains(&rf)
                        {
                            continue;
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{:<6}", r.method.as_str()))
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(palette.success)),
                            );
                            ui.label(RichText::new(&r.path).monospace().small().strong());
                            ui.label(
                                RichText::new(format!("[{}]", r.framework))
                                    .small()
                                    .color(to_color(palette.accent_secondary)),
                            );
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(format!("{}:{}", r.rel_path, r.line))
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.accent)),
                                )
                                .on_hover_text("Abrir handler no código")
                                .clicked()
                            {
                                *action = Some(DevSuiteAction::OpenFileAtLine(
                                    r.source_file.clone(),
                                    r.line,
                                ));
                            }
                        });
                    }
                });
        }
        ProSubTab::Rename => {
            ui.horizontal_wrapped(|ui| {
                ui.label("De:");
                ui.add(
                    TextEdit::singleline(&mut state.rename_old)
                        .desired_width(150.0)
                        .hint_text("SimboloAntigo"),
                );
                ui.label("Para:");
                ui.add(
                    TextEdit::singleline(&mut state.rename_new)
                        .desired_width(150.0)
                        .hint_text("SimboloNovo"),
                );
                if ds_secondary_button(ui, "Visualizar", workspace_root.is_some(), palette)
                    .clicked()
                    && let Some(root) = workspace_root
                {
                    match preview_symbol_rename(root, &state.rename_old, &state.rename_new) {
                        Ok(hits) => {
                            let n = hits.len();
                            state.rename_hits = hits;
                            *action = Some(DevSuiteAction::Notice(format!(
                                "Preview: {n} ocorrência(s) exatas encontradas."
                            )));
                        }
                        Err(e) => *action = Some(DevSuiteAction::Notice(e)),
                    }
                }
                if ds_primary_button(
                    ui,
                    "Aplicar Refatoração",
                    workspace_root.is_some() && !state.rename_hits.is_empty(),
                    false,
                    palette,
                )
                .clicked()
                    && let Some(root) = workspace_root
                {
                    match apply_symbol_rename(root, &state.rename_old, &state.rename_new) {
                        Ok(sum) => {
                            state.rename_hits.clear();
                            *action = Some(DevSuiteAction::Notice(format!(
                                "Renomeado: {} substituição(ões) em {} arquivo(s).",
                                sum.replacements, sum.files_modified
                            )));
                        }
                        Err(e) => *action = Some(DevSuiteAction::Notice(e)),
                    }
                }
            });
            ui.separator();
            ScrollArea::vertical().id_salt("cj_rename_hits").show(ui, |ui| {
                for hit in &state.rename_hits {
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(format!("{}:{}", hit.rel_path, hit.line))
                                .monospace()
                                .small()
                                .color(to_color(palette.accent)),
                        )
                        .clicked()
                    {
                        *action = Some(DevSuiteAction::OpenFileAtLine(hit.path.clone(), hit.line));
                    }
                    ui.label(RichText::new(format!("  - {}", hit.before)).monospace().small().color(to_color(palette.danger)));
                    ui.label(RichText::new(format!("  + {}", hit.after)).monospace().small().color(to_color(palette.success)));
                }
            });
        }
        ProSubTab::GitHub => {
            let repo_lbl = state.gh_slug.as_ref().map_or_else(
                || "Nenhum remote GitHub detectado no workspace".to_owned(),
                |s| format!("{}/{}", s.owner, s.repo),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(repo_lbl).strong().color(to_color(palette.accent)));
                ui.add(
                    TextEdit::singleline(&mut state.gh_token)
                        .password(true)
                        .desired_width(150.0)
                        .hint_text("Token (opcional, p/ privado)"),
                );
                if ds_primary_button(
                    ui,
                    "Carregar PRs & Issues",
                    !state.busy && state.gh_slug.is_some(),
                    false,
                    palette,
                )
                .clicked()
                    && let Some(slug) = state.gh_slug.clone()
                {
                    let tok = (!state.gh_token.trim().is_empty()).then(|| state.gh_token.clone());
                    state.spawn_job(ui.ctx().clone(), move || DevSuiteWorkerMsg::GitHubData {
                        prs: fetch_github_prs(&slug, tok.as_deref()),
                        issues: fetch_github_issues(&slug, tok.as_deref()),
                    });
                }
            });
            if let Some(err) = &state.gh_error {
                ui.label(RichText::new(err).small().color(to_color(palette.danger)));
            }
            ui.separator();
            let mut checkout_pr_num = None;
            ScrollArea::vertical().id_salt("cj_gh_scroll").show(ui, |ui| {
                ui.label(RichText::new(format!("Pull Requests ({})", state.gh_prs.len())).strong());
                for pr in &state.gh_prs {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("#{}", pr.number))
                                .monospace()
                                .strong()
                                .color(to_color(palette.success)),
                        );
                        ui.label(RichText::new(&pr.title).strong());
                        ui.label(
                            RichText::new(format!("({} -> {} · @{})", pr.head_ref, pr.base_ref, pr.author))
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                        if workspace_root.is_some() && ui.small_button("Checkout").clicked() {
                            checkout_pr_num = Some(pr.number);
                        }
                        if !pr.url.is_empty() && ui.small_button("Abrir").clicked() {
                            let _ = webbrowser::open(&pr.url);
                        }
                    });
                }
                ui.add_space(8.0);
                ui.label(RichText::new(format!("Issues ({})", state.gh_issues.len())).strong());
                for iss in &state.gh_issues {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("#{}", iss.number))
                                .monospace()
                                .strong()
                                .color(to_color(palette.accent_secondary)),
                        );
                        ui.label(&iss.title);
                        ui.label(
                            RichText::new(format!("@{}", iss.author))
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                        if !iss.url.is_empty() && ui.small_button("Abrir").clicked() {
                            let _ = webbrowser::open(&iss.url);
                        }
                    });
                }
            });
            if let Some(pr_num) = checkout_pr_num
                && let Some(root) = workspace_root
            {
                let r = root.to_path_buf();
                state.spawn_job(ui.ctx().clone(), move || {
                    DevSuiteWorkerMsg::GitHubCheckout(checkout_github_pr(&r, pr_num))
                });
            }
        }
        ProSubTab::E2e => {
            ui.horizontal(|ui| {
                if ui.small_button("+ Passo E2E").clicked() {
                    state.e2e_steps.push(E2eFlowStep::default());
                }
                if ds_primary_button(
                    ui,
                    if state.busy { "Executando E2E..." } else { "Rodar Fluxo E2E" },
                    !state.busy && !state.e2e_steps.is_empty(),
                    false,
                    palette,
                )
                .clicked()
                {
                    let steps = state.e2e_steps.clone();
                    let root = workspace_root.map(Path::to_path_buf);
                    state.spawn_job(ui.ctx().clone(), move || {
                        DevSuiteWorkerMsg::E2eDone(run_e2e_flow(
                            root.as_deref(),
                            &steps,
                            &BTreeMap::new(),
                        ))
                    });
                }
            });
            ui.add_space(4.0);
            let mut rm_idx = None;
            ScrollArea::vertical().id_salt("cj_e2e_scroll").show(ui, |ui| {
                for (i, step) in state.e2e_steps.iter_mut().enumerate() {
                    Frame::new()
                        .fill(to_color(palette.bg_panel))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(6))
                        .stroke(Stroke::new(1.0, to_color(palette.border)))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("#{}", i + 1)).strong());
                                ui.add(TextEdit::singleline(&mut step.name).desired_width(130.0));
                                egui::ComboBox::from_id_salt(("cj_e2e_kind", i))
                                    .selected_text(step.kind.label())
                                    .show_ui(ui, |ui| {
                                        for k in E2eStepKind::ALL {
                                            ui.selectable_value(&mut step.kind, k, k.label());
                                        }
                                    });
                                if step.kind == E2eStepKind::HttpCheck {
                                    egui::ComboBox::from_id_salt(("cj_e2e_method", i))
                                        .width(70.0)
                                        .selected_text(step.method.as_str())
                                        .show_ui(ui, |ui| {
                                            for m in HttpMethod::ALL {
                                                ui.selectable_value(&mut step.method, m, m.as_str());
                                            }
                                        });
                                }
                                if ui.small_button("×").clicked() {
                                    rm_idx = Some(i);
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut step.target)
                                        .desired_width(260.0)
                                        .hint_text(if step.kind == E2eStepKind::CliCommand {
                                            "cargo test / pytest / npm test"
                                        } else {
                                            "https://... ou http://localhost:..."
                                        }),
                                );
                                ui.add(
                                    TextEdit::singleline(&mut step.must_contain)
                                        .desired_width(130.0)
                                        .hint_text("deve conter..."),
                                );
                                if step.kind == E2eStepKind::HttpCheck {
                                    ui.add(
                                        TextEdit::singleline(&mut step.capture_var)
                                            .desired_width(80.0)
                                            .hint_text("var"),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut step.capture_expr)
                                            .desired_width(130.0)
                                            .hint_text("res.body.token"),
                                    );
                                }
                            });
                        });
                    ui.add_space(3.0);
                }
                if let Some(report) = &state.e2e_report {
                    ui.add_space(6.0);
                    ui.separator();
                    let ok = report.results.iter().filter(|r| r.passed).count();
                    ui.label(
                        RichText::new(format!(
                            "Resultado E2E: {ok}/{} OK ({} ms)",
                            report.results.len(),
                            report.total_ms
                        ))
                        .strong()
                        .color(if ok == report.results.len() {
                            to_color(palette.success)
                        } else {
                            to_color(palette.danger)
                        }),
                    );
                    for r in &report.results {
                        let col = if r.passed {
                            to_color(palette.success)
                        } else {
                            to_color(palette.danger)
                        };
                        ui.label(
                            RichText::new(format!(
                                "[{}] {} ({} ms) — {}",
                                if r.passed { "PASS" } else { "FAIL" },
                                r.step_name,
                                r.elapsed_ms,
                                r.detail
                            ))
                            .monospace()
                            .small()
                            .color(col),
                        );
                    }
                }
            });
            if let Some(i) = rm_idx {
                state.e2e_steps.remove(i);
            }
        }
        ProSubTab::BrowserE2e => {
            render_browser_e2e_subtab(ui, state, workspace_root, palette, action);
        }
        ProSubTab::OsTesting => {
            render_os_testing_subtab(ui, state, workspace_root, palette);
        }
        ProSubTab::EvidencePdf => {
            render_evidence_pdf_subtab(ui, state, evidence_output_dir, palette, action);
        }
    }
}

#[allow(clippy::too_many_lines)]
fn render_log_analyzer_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    ui.horizontal_wrapped(|ui| {
        if ds_primary_button(
            ui,
            "Analisar Logs & Stacktraces",
            !state.log_input.trim().is_empty(),
            false,
            palette,
        )
        .clicked()
        {
            let rep = analyze_logs_and_stacktraces(&state.log_input, workspace_root);
            let msg = format!(
                "Analisado: {} grupo(s) de erro · {} frame(s) do seu projeto.",
                rep.groups.len(),
                rep.workspace_frames
            );
            state.log_report = Some(rep);
            *action = Some(DevSuiteAction::Notice(msg));
        }
        if ui.small_button("Abrir .log...").clicked()
            && let Some(p) = rfd::FileDialog::new()
                .add_filter("Logs / Texto", &["log", "txt", "out"])
                .pick_file()
        {
            match fs::read_to_string(&p) {
                Ok(raw) => {
                    state.log_input = raw;
                    state.log_report =
                        Some(analyze_logs_and_stacktraces(&state.log_input, workspace_root));
                }
                Err(e) => *action = Some(DevSuiteAction::Notice(format!("Erro ao ler log: {e}"))),
            }
        }
        if !state.docker_logs.is_empty() && ui.small_button("Usar Logs do Docker").clicked() {
            state.log_input.clone_from(&state.docker_logs);
            state.log_report = Some(analyze_logs_and_stacktraces(&state.log_input, workspace_root));
        }
        ui.checkbox(
            &mut state.log_only_workspace_frames,
            "Apenas frames do meu projeto",
        );
    });

    ui.add_space(4.0);
    ui.add(
        TextEdit::multiline(&mut state.log_input)
            .code_editor()
            .desired_rows(6)
            .desired_width(ui.available_width())
            .hint_text(
                "Cole logs brutos de produção (Java/Spring, Python/Django, Node/TS, Rust, Go, C#, PHP, Nginx)...",
            ),
    );
    ui.separator();

    let Some(report) = &state.log_report else {
        ui.label(
            RichText::new(
                "Cole qualquer stacktrace ou log acima e clique em 'Analisar' para agrupar erros repetidos, clicar nos frames do seu código e corrigir com IA.",
            )
            .small()
            .color(to_color(palette.text_muted)),
        );
        return;
    };

    ui.label(
        RichText::new(format!(
            "{} linhas analisadas · {} grupo(s) únicos · {} frame(s) resolvidos no seu workspace",
            report.total_lines,
            report.groups.len(),
            report.workspace_frames
        ))
        .small()
        .strong()
        .color(to_color(palette.accent)),
    );
    ui.add_space(4.0);

    ScrollArea::vertical()
        .id_salt("cj_log_analyzer_groups")
        .show(ui, |ui| {
            for grp in &report.groups {
                let sev_col = match grp.severity {
                    LogSeverity::Fatal | LogSeverity::Error => to_color(palette.danger),
                    LogSeverity::Warn => to_color(palette.accent_secondary),
                };
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(grp.severity.label())
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(sev_col),
                            );
                            ui.label(
                                RichText::new(format!("×{}", grp.count))
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                            ui.label(RichText::new(&grp.sample_message).small().strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ds_secondary_button(ui, "Corrigir com IA", true, palette)
                                    .clicked()
                                {
                                    let prompt = build_ai_log_fix_prompt(grp);
                                    *action = Some(DevSuiteAction::SendAiPrompt(prompt));
                                }
                            });
                        });
                        for f in &grp.frames {
                            if state.log_only_workspace_frames && !f.in_workspace {
                                continue;
                            }
                            if let Some(resolved) = &f.resolved_path {
                                let label = f.rel_path.as_deref().unwrap_or(&f.file_hint);
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(format!("  ▶ {label}:{}  (seu projeto)", f.line))
                                            .monospace()
                                            .small()
                                            .strong()
                                            .color(to_color(palette.success)),
                                    )
                                    .on_hover_text(&f.raw_line)
                                    .clicked()
                                {
                                    *action = Some(DevSuiteAction::OpenFileAtLine(
                                        resolved.clone(),
                                        f.line,
                                    ));
                                }
                            } else {
                                ui.label(
                                    RichText::new(format!("    {}:{}", f.file_hint, f.line))
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                );
                            }
                        }
                    });
                ui.add_space(4.0);
            }
        });
}

fn arch_group_color(idx: usize) -> Color32 {
    const COLORS: [Color32; 8] = [
        Color32::from_rgb(56, 189, 248),  // sky
        Color32::from_rgb(52, 211, 153),  // emerald
        Color32::from_rgb(167, 139, 250), // violet
        Color32::from_rgb(251, 191, 36),  // amber
        Color32::from_rgb(244, 114, 182), // pink
        Color32::from_rgb(96, 165, 250),  // blue
        Color32::from_rgb(45, 212, 191),  // teal
        Color32::from_rgb(251, 146, 60),  // orange
    ];
    COLORS[idx % COLORS.len()]
}

#[allow(clippy::too_many_lines)]
fn render_arch_map_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    ui.horizontal_wrapped(|ui| {
        if ds_primary_button(
            ui,
            "Mapear Arquitetura do Projeto",
            workspace_root.is_some(),
            false,
            palette,
        )
        .clicked()
            && let Some(root) = workspace_root
        {
            let map = analyze_workspace_architecture(root);
            let msg = format!(
                "Mapa gerado: {} módulos · {} dependências · {} ciclo(s).",
                map.nodes.len(),
                map.edges.len(),
                map.cycles.len()
            );
            state.arch_map = Some(map);
            state.arch_zoom = 1.0;
            state.arch_pan = Vec2::ZERO;
            *action = Some(DevSuiteAction::Notice(msg));
        }
        ui.add(
            TextEdit::singleline(&mut state.arch_filter)
                .desired_width(155.0)
                .hint_text("Filtrar módulo/pasta..."),
        );
        ui.checkbox(&mut state.arch_only_cycles, "Apenas ciclos");
        if ui.small_button("−").clicked() {
            state.arch_zoom = (state.arch_zoom * 0.82).clamp(0.35, 3.0);
        }
        if ui.small_button("+").clicked() {
            state.arch_zoom = (state.arch_zoom * 1.22).clamp(0.35, 3.0);
        }
        if ui.small_button("Resetar View").clicked() {
            state.arch_zoom = 1.0;
            state.arch_pan = Vec2::ZERO;
        }
    });

    let Some(map) = &state.arch_map else {
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Clique em 'Mapear Arquitetura do Projeto' para desenhar o grafo interativo de imports/módulos (TS/JS, Python, Java/Kotlin, Rust, Go, C#, PHP, C/C++, Ruby, Elixir, Dart) e detectar dependências circulares.",
            )
            .small()
            .color(to_color(palette.text_muted)),
        );
        return;
    };

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "{} módulos · {} conexões · {} grupos",
                map.nodes.len(),
                map.edges.len(),
                map.groups.len()
            ))
            .small()
            .color(to_color(palette.text_muted)),
        );
        let cyc_col = if map.cycles.is_empty() {
            to_color(palette.success)
        } else {
            to_color(palette.danger)
        };
        ui.label(
            RichText::new(if map.cycles.is_empty() {
                "● 0 dependências circulares"
            } else {
                "● Dependências circulares detectadas!"
            })
            .small()
            .strong()
            .color(cyc_col),
        );
    });

    let canvas_h = (ui.available_height() - 135.0).max(260.0);
    let desired = vec2(ui.available_width(), canvas_h);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());

    if resp.dragged() {
        state.arch_pan += resp.drag_delta();
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = if scroll > 0.0 { 1.08 } else { 0.92 };
            state.arch_zoom = (state.arch_zoom * factor).clamp(0.35, 3.0);
        }
    }

    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(8), to_color(palette.bg_editor));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, to_color(palette.border)),
        StrokeKind::Inside,
    );

    let center = rect.center() + state.arch_pan;
    let zoom = state.arch_zoom;
    let filter_low = state.arch_filter.trim().to_ascii_lowercase();
    let visible: Vec<bool> = map
        .nodes
        .iter()
        .map(|n| {
            let cyc_ok = !state.arch_only_cycles || n.in_cycle;
            let text_ok = filter_low.is_empty()
                || n.rel_path.to_ascii_lowercase().contains(&filter_low)
                || n.group.to_ascii_lowercase().contains(&filter_low);
            cyc_ok && text_ok
        })
        .collect();

    let to_screen = |x: f32, y: f32| pos2(center.x + x * zoom, center.y + y * zoom);
    let hovered = state.arch_hovered_node;

    // Draw directional dependency edges
    for edge in &map.edges {
        if !visible[edge.from] || !visible[edge.to] {
            continue;
        }
        let a = to_screen(map.nodes[edge.from].x, map.nodes[edge.from].y);
        let b = to_screen(map.nodes[edge.to].x, map.nodes[edge.to].y);
        let (col, width) = if edge.is_cycle {
            (Color32::from_rgba_unmultiplied(244, 63, 94, 210), 1.8)
        } else if hovered == Some(edge.from) {
            (to_color(palette.accent), 2.0)
        } else if hovered == Some(edge.to) {
            (to_color(palette.success), 2.0)
        } else {
            (Color32::from_rgba_unmultiplied(148, 163, 184, 58), 1.0)
        };
        p.line_segment([a, b], Stroke::new(width, col));
        // Small arrowhead near target node
        let dir = b - a;
        let dist = dir.length();
        if dist > 20.0 {
            let u = dir / dist;
            let tip = b - u * (13.0 * zoom.clamp(0.7, 1.3));
            let perp = vec2(-u.y, u.x);
            let wing1 = tip - u * 6.0 + perp * 3.2;
            let wing2 = tip - u * 6.0 - perp * 3.2;
            p.line_segment([tip, wing1], Stroke::new(width, col));
            p.line_segment([tip, wing2], Stroke::new(width, col));
        }
    }

    // Draw interactive module nodes
    let pointer = resp.hover_pos();
    let mut new_hover = None;
    let mut clicked_file: Option<PathBuf> = None;

    for node in &map.nodes {
        if !visible[node.id] {
            continue;
        }
        let pos = to_screen(node.x, node.y);
        let r = (7.5 + (node.in_degree.min(10) as f32) * 0.9) * zoom.clamp(0.7, 1.4);
        let is_hit = pointer.is_some_and(|pt| pt.distance(pos) <= r + 5.0);
        if is_hit {
            new_hover = Some(node.id);
            if resp.clicked() {
                clicked_file = Some(node.full_path.clone());
            }
        }
        let grp_idx = map
            .groups
            .iter()
            .position(|g| g == &node.group)
            .unwrap_or(0);
        let fill = if node.in_cycle {
            to_color(palette.danger)
        } else {
            arch_group_color(grp_idx)
        };
        if is_hit {
            p.circle_filled(pos, r + 4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 40));
        }
        p.circle_filled(pos, r, fill);
        p.circle_stroke(pos, r, Stroke::new(1.2, to_color(palette.bg_app)));
        if zoom >= 0.72 || is_hit || node.in_cycle || node.in_degree >= 3 {
            p.text(
                pos2(pos.x, pos.y + r + 8.0),
                Align2::CENTER_CENTER,
                &node.label,
                FontId::proportional((10.5 * zoom.clamp(0.8, 1.2)).clamp(9.0, 13.0)),
                if is_hit {
                    Color32::WHITE
                } else {
                    to_color(palette.text_primary)
                },
            );
        }
    }
    state.arch_hovered_node = new_hover;

    if let Some(id) = new_hover
        && let Some(node) = map.nodes.get(id)
    {
        resp.on_hover_text(format!(
            "{} [{}]\nGrupo: {} · Usado por: {} · Importa: {}{}\n(Clique para abrir o arquivo)",
            node.rel_path,
            node.language,
            node.group,
            node.in_degree,
            node.out_degree,
            if node.in_cycle {
                "\n⚠ Faz parte de dependência circular!"
            } else {
                ""
            }
        ));
    }

    if let Some(path) = clicked_file {
        *action = Some(DevSuiteAction::OpenFileAtLine(path, 1));
    }

    ui.add_space(6.0);
    // Compact bottom summary: Cycles + Top External Libraries
    ScrollArea::vertical()
        .id_salt("cj_arch_footer_scroll")
        .max_height(115.0)
        .show(ui, |ui| {
            if !map.cycles.is_empty() {
                ui.label(
                    RichText::new(format!("Dependências Circulares ({}):", map.cycles.len()))
                        .small()
                        .strong()
                        .color(to_color(palette.danger)),
                );
                for cyc in &map.cycles {
                    ui.label(
                        RichText::new(format!("  ↻ {}", cyc.join("  ↔  ")))
                            .monospace()
                            .small()
                            .color(to_color(palette.danger)),
                    );
                }
            }
            if !map.external_libs.is_empty() {
                let libs: Vec<String> = map
                    .external_libs
                    .iter()
                    .take(16)
                    .map(|(k, c)| format!("{k} ({c})"))
                    .collect();
                ui.label(
                    RichText::new(format!("Bibliotecas externas detectadas: {}", libs.join(" · ")))
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            }
        });
}

fn render_updater_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    palette: ThemePalette,
) {
    Frame::new()
        .fill(to_color(palette.bg_panel))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "CreatingJ Studio — Versão instalada: v{STUDIO_CURRENT_VERSION}"
                ))
                .strong()
                .color(to_color(palette.text_primary)),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Canal de atualização:").small());
                ui.add(
                    TextEdit::singleline(&mut state.update_url)
                        .desired_width((ui.available_width() - 170.0).max(180.0)),
                );
                if ds_primary_button(
                    ui,
                    if state.busy {
                        "Verificando..."
                    } else {
                        "Verificar Atualizações"
                    },
                    !state.busy,
                    false,
                    palette,
                )
                .clicked()
                {
                    let url = state.update_url.clone();
                    state.spawn_job(ui.ctx().clone(), move || {
                        DevSuiteWorkerMsg::UpdateCheck(check_for_updates(&url))
                    });
                }
            });

            if let Some(err) = &state.update_error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).small().color(to_color(palette.danger)));
            }

            if let Some(info) = state.update_result.clone() {
                ui.add_space(8.0);
                ui.separator();
                let status_col = if info.update_available {
                    to_color(palette.success)
                } else {
                    to_color(palette.accent)
                };
                ui.label(
                    RichText::new(if info.update_available {
                        format!(
                            "Nova versão disponível: v{} (atual v{})",
                            info.latest_version, info.current_version
                        )
                    } else {
                        format!("Você já está na versão mais recente (v{}).", info.current_version)
                    })
                    .strong()
                    .color(status_col),
                );
                if !info.release_notes.trim().is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&info.release_notes)
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                }
                if info.update_available && !info.download_url.is_empty() {
                    ui.add_space(8.0);
                    if ds_primary_button(
                        ui,
                        "Baixar e Atualizar em 1 Clique",
                        !state.busy,
                        false,
                        palette,
                    )
                    .clicked()
                    {
                        let url = info.download_url;
                        let sha = info.sha256;
                        state.spawn_job(ui.ctx().clone(), move || {
                            DevSuiteWorkerMsg::UpdateDownload(download_and_launch_update(
                                &url,
                                sha.as_deref(),
                            ))
                        });
                    }
                }
            }
        });
}

pub fn build_review_prompt_helper(branch: &str, origin: Option<&str>, diff: &str) -> String {
    build_ai_code_review_prompt(branch, origin, diff)
}

// ---------------------------------------------------------------------------
// 9. Browser E2E (Playwright-Native CDP) & OS/PC Testing Subtabs
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_browser_e2e_subtab(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    let browser_info = detect_installed_browser().map_or_else(
        || "Nenhum navegador Chromium detectado (defina CREATINGJ_BROWSER_PATH)".to_owned(),
        |p| format!("Motor CDP nativo pronto: {}", p.display()),
    );
    ui.label(
        RichText::new(browser_info)
            .small()
            .color(to_color(palette.text_muted)),
    );
    ui.add_space(4.0);

    ui.horizontal_wrapped(|ui| {
        if ui.small_button("+ Passo Browser").clicked() {
            state.browser_e2e_steps.push(BrowserE2eStep {
                name: format!("Passo {}", state.browser_e2e_steps.len() + 1),
                kind: BrowserStepKind::AssertVisible,
                locator_or_target: "role=button[name=\"Entrar\"]".to_owned(),
                value: String::new(),
                timeout_ms: 8_000,
            });
        }
        ui.checkbox(&mut state.browser_e2e_headless, "Headless (oculto)");
        if ds_primary_button(
            ui,
            if state.busy {
                "Executando Browser E2E..."
            } else {
                "Rodar Browser E2E"
            },
            !state.busy && !state.browser_e2e_steps.is_empty(),
            false,
            palette,
        )
        .clicked()
        {
            let steps = state.browser_e2e_steps.clone();
            let headless = state.browser_e2e_headless;
            let root = workspace_root.map(Path::to_path_buf);
            state.spawn_job(ui.ctx().clone(), move || {
                DevSuiteWorkerMsg::BrowserE2eDone(run_browser_e2e_suite(
                    &steps,
                    headless,
                    root.as_deref(),
                ))
            });
        }
        if let Some(report) = &state.browser_e2e_report
            && !report.all_passed()
            && ds_secondary_button(ui, "Depurar Falha com IA", true, palette).clicked()
        {
            *action = Some(DevSuiteAction::SendAiPrompt(build_ai_e2e_debug_prompt(
                report,
            )));
        }
    });

    ui.label(
        RichText::new(
            "Locators estilo Playwright: css=... | testid=... | role=button[name=\"Entrar\"] | text=... | label=... | xpath=...",
        )
        .small()
        .color(to_color(palette.text_muted)),
    );
    if let Some(err) = &state.browser_e2e_error {
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    ui.add_space(4.0);

    let mut rm_idx = None;
    ScrollArea::vertical()
        .id_salt("cj_browser_e2e_scroll")
        .show(ui, |ui| {
            for (i, step) in state.browser_e2e_steps.iter_mut().enumerate() {
                Frame::new()
                    .fill(to_color(palette.bg_elevated))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut step.name)
                                    .desired_width(140.0)
                                    .hint_text("Nome do passo"),
                            );
                            egui::ComboBox::from_id_salt(("cj_be2e_kind", i))
                                .selected_text(step.kind.label())
                                .show_ui(ui, |ui| {
                                    for k in BrowserStepKind::ALL {
                                        ui.selectable_value(&mut step.kind, k, k.label());
                                    }
                                });
                            if ui.small_button("X").clicked() {
                                rm_idx = Some(i);
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut step.locator_or_target)
                                    .desired_width(280.0)
                                    .hint_text(match step.kind {
                                        BrowserStepKind::Navigate | BrowserStepKind::AssertUrl => {
                                            "URL (ex.: http://localhost:4200)"
                                        }
                                        BrowserStepKind::SetViewport => {
                                            "1440x900 | tablet | mobile"
                                        }
                                        BrowserStepKind::EvalJs => "Expressão JS (ex.: document.title)",
                                        _ => "Locator (css=, testid=, role=, text=, label=)",
                                    }),
                            );
                            ui.add(
                                TextEdit::singleline(&mut step.value)
                                    .desired_width(180.0)
                                    .hint_text("Valor / texto / tecla / tag PNG"),
                            );
                        });
                    });
                ui.add_space(4.0);
            }

            if let Some(report) = &state.browser_e2e_report {
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "Trace Browser E2E: {}/{} OK · {} ms · Console errs: {} · Network fails: {}",
                        report.passed_count(),
                        report.traces.len(),
                        report.total_ms,
                        report.console_errors.len(),
                        report.network_failures.len()
                    ))
                    .strong()
                    .color(to_color(if report.all_passed() {
                        palette.success
                    } else {
                        palette.danger
                    })),
                );
                for tr in &report.traces {
                    let col = if tr.passed {
                        to_color(palette.success)
                    } else {
                        to_color(palette.danger)
                    };
                    ui.label(
                        RichText::new(format!(
                            "[{}] {} ({}) · {} ms — {}",
                            if tr.passed { "PASS" } else { "FAIL" },
                            tr.step_name,
                            tr.kind.label(),
                            tr.elapsed_ms,
                            tr.detail
                        ))
                        .monospace()
                        .small()
                        .color(col),
                    );
                }
                for ce in report.console_errors.iter().take(5) {
                    ui.label(
                        RichText::new(format!("Console error: {ce}"))
                            .small()
                            .color(to_color(palette.warning)),
                    );
                }
            }
        });
    if let Some(i) = rm_idx {
        state.browser_e2e_steps.remove(i);
    }
}

#[allow(clippy::too_many_lines)]
fn render_os_testing_subtab(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) {
    ui.horizontal_wrapped(|ui| {
        if ds_secondary_button(ui, "Listar Janelas do PC", !state.busy, palette).clicked() {
            state.spawn_job(ui.ctx().clone(), || {
                DevSuiteWorkerMsg::OsWindowsLoaded(list_open_windows())
            });
        }
        if ds_secondary_button(ui, "Screenshot Tela Agora", !state.busy, palette).clicked() {
            let dir = workspace_root.map_or_else(
                || std::env::temp_dir().join("creatingj-os-captures"),
                |r| r.join(".creatingj").join("os-captures"),
            );
            state.spawn_job(ui.ctx().clone(), move || {
                DevSuiteWorkerMsg::OsScreenshotDone(capture_screen_png(&dir, "manual"))
            });
        }
        if ui.small_button("+ Passo PC/SO").clicked() {
            state.os_steps.push(OsTestStep::default());
        }
        if ds_primary_button(
            ui,
            if state.busy {
                "Executando no PC..."
            } else {
                "Rodar Testes PC/SO"
            },
            !state.busy && !state.os_steps.is_empty(),
            false,
            palette,
        )
        .clicked()
        {
            let steps = state.os_steps.clone();
            let allow = state.os_allow_input;
            let root = workspace_root.map(Path::to_path_buf);
            state.spawn_job(ui.ctx().clone(), move || {
                DevSuiteWorkerMsg::OsTestDone(run_os_test_steps(&steps, allow, root.as_deref()))
            });
        }
    });

    ui.checkbox(
        &mut state.os_allow_input,
        "Autorizar controle de mouse/teclado do PC (opt-in de segurança)",
    );
    if let Some(err) = &state.os_error {
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    ui.add_space(4.0);

    let mut rm_idx = None;
    ScrollArea::vertical()
        .id_salt("cj_os_test_scroll")
        .show(ui, |ui| {
            for (i, step) in state.os_steps.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut step.name)
                            .desired_width(130.0)
                            .hint_text("Nome"),
                    );
                    egui::ComboBox::from_id_salt(("cj_os_kind", i))
                        .selected_text(step.kind.label())
                        .show_ui(ui, |ui| {
                            for k in OsActionKind::ALL {
                                ui.selectable_value(&mut step.kind, k, k.label());
                            }
                        });
                    ui.add(
                        TextEdit::singleline(&mut step.target)
                            .desired_width(220.0)
                            .hint_text("127.0.0.1:8080 | processo | janela | x,y | texto"),
                    );
                    if ui.small_button("X").clicked() {
                        rm_idx = Some(i);
                    }
                });
            }

            if let Some(report) = &state.os_report {
                ui.separator();
                for r in &report.results {
                    let col = if r.passed {
                        to_color(palette.success)
                    } else {
                        to_color(palette.danger)
                    };
                    ui.label(
                        RichText::new(format!(
                            "[{}] {} ({} ms) — {}",
                            if r.passed { "PASS" } else { "FAIL" },
                            r.step_name,
                            r.elapsed_ms,
                            r.detail
                        ))
                        .monospace()
                        .small()
                        .color(col),
                    );
                }
            }

            if !state.os_windows.is_empty() {
                ui.separator();
                ui.label(
                    RichText::new(format!("Janelas abertas ({})", state.os_windows.len()))
                        .strong()
                        .small(),
                );
                for w in state.os_windows.iter().take(25) {
                    ui.label(
                        RichText::new(format!("[PID {}] {} — {}", w.pid, w.process_name, w.title))
                            .monospace()
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                }
            }
        });
    if let Some(i) = rm_idx {
        state.os_steps.remove(i);
    }
}

// ---------------------------------------------------------------------------
// 10. Performance & Load Testing Workbench (JMeter / k6 Native in Rust)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_performance_workbench(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Motor de Testes de Performance & Carga (Estilo JMeter — Rust Nativo)")
                    .strong(),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("cj_perf_method")
                    .selected_text(state.perf_config.method.as_str())
                    .width(78.0)
                    .show_ui(ui, |ui| {
                        for m in HttpMethod::ALL {
                            ui.selectable_value(&mut state.perf_config.method, m, m.as_str());
                        }
                    });
                ui.add(
                    TextEdit::singleline(&mut state.perf_config.url)
                        .desired_width(360.0)
                        .hint_text("https://sua-api.com/endpoint (aceita {{$vu}}, {{$iter}}, {{$uuid}})"),
                );
                if state.perf_cancel.is_some() {
                    if ds_secondary_button(ui, "Cancelar Carga", true, palette).clicked()
                        && let Some(flag) = &state.perf_cancel
                    {
                        flag.store(true, Ordering::Relaxed);
                    }
                } else if ds_primary_button(
                    ui,
                    "Iniciar Teste de Carga",
                    !state.busy && !state.perf_config.url.trim().is_empty(),
                    false,
                    palette,
                )
                .clicked()
                {
                    let cfg = state.perf_config.clone();
                    let cancel = Arc::new(AtomicBool::new(false));
                    state.perf_cancel = Some(Arc::clone(&cancel));
                    state.spawn_job(ui.ctx().clone(), move || {
                        DevSuiteWorkerMsg::PerfDone(run_performance_test(&cfg, Some(cancel)))
                    });
                }
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("VUs:");
                ui.add(egui::DragValue::new(&mut state.perf_config.virtual_users).range(1..=200));
                ui.label("Duração (s):");
                ui.add(egui::DragValue::new(&mut state.perf_config.duration_secs).range(1..=300));
                ui.label("Ramp-up (s):");
                ui.add(egui::DragValue::new(&mut state.perf_config.ramp_up_secs).range(0..=60));
                ui.label("Think (ms):");
                ui.add(egui::DragValue::new(&mut state.perf_config.think_time_ms).range(0..=5000));
                ui.label("Status esp.:");
                ui.add(
                    egui::DragValue::new(&mut state.perf_config.expected_status).range(0..=599),
                );
                ui.label("SLA P95 (ms):");
                ui.add(
                    egui::DragValue::new(&mut state.perf_config.sla_max_p95_ms)
                        .range(0.0..=30_000.0)
                        .speed(10.0),
                );
                ui.label("SLA Erro (%):");
                ui.add(
                    egui::DragValue::new(&mut state.perf_config.sla_max_error_pct)
                        .range(0.0..=100.0)
                        .speed(0.5),
                );
            });

            if matches!(
                state.perf_config.method,
                HttpMethod::Post | HttpMethod::Put | HttpMethod::Patch
            ) {
                ui.add_space(4.0);
                ui.add(
                    TextEdit::multiline(&mut state.perf_config.body_json)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text("Body JSON opcional (suporta {{$uuid}}, {{$randomInt}}, {{$vu}})"),
                );
            }
        });

    if let Some(err) = &state.perf_error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }

    if let Some(report) = state.perf_report.clone() {
        ui.add_space(8.0);
        ScrollArea::vertical()
            .id_salt("cj_perf_report_scroll")
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let sla_col = if report.sla_passed {
                        to_color(palette.success)
                    } else {
                        to_color(palette.danger)
                    };
                    ui.label(
                        RichText::new(if report.sla_passed {
                            "SLA APROVADO"
                        } else {
                            "SLA REPROVADO"
                        })
                        .strong()
                        .color(sla_col),
                    );
                    ui.label(
                        RichText::new(format!(
                            "· {:.1} req/s · {} reqs ({:.2}% erro) · {:.1} KB/s · {:.1}s",
                            report.rps,
                            report.total_requests,
                            report.error_rate_pct,
                            report.throughput_kb_s,
                            report.elapsed_secs
                        ))
                        .monospace(),
                    );
                    if ds_secondary_button(ui, "Analisar Gargalo com IA", true, palette).clicked() {
                        *action = Some(DevSuiteAction::SendAiPrompt(
                            build_ai_perf_analysis_prompt(&report),
                        ));
                    }
                    if ui.small_button("Copiar JSON").clicked() {
                        ui.ctx().copy_text(export_perf_report_json(&report));
                        *action = Some(DevSuiteAction::Notice(
                            "Relatório de performance (JSON) copiado.".to_owned(),
                        ));
                    }
                    if ui.small_button("Copiar CSV").clicked() {
                        ui.ctx().copy_text(export_perf_report_csv(&report));
                        *action = Some(DevSuiteAction::Notice(
                            "Relatório de performance (CSV) copiado.".to_owned(),
                        ));
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Latências (ms): min={:.1} | avg={:.1} | P50={:.1} | P90={:.1} | P95={:.1} | P99={:.1} | max={:.1}",
                        report.min_ms,
                        report.avg_ms,
                        report.p50_ms,
                        report.p90_ms,
                        report.p95_ms,
                        report.p99_ms,
                        report.max_ms
                    ))
                    .monospace()
                    .small(),
                );

                for fail in &report.sla_failures {
                    ui.label(
                        RichText::new(format!("! {fail}"))
                            .small()
                            .color(to_color(palette.danger)),
                    );
                }

                ui.add_space(6.0);
                ui.label(RichText::new("Histograma de Latência").strong().small());
                let max_bucket = report
                    .histogram
                    .iter()
                    .map(|b| b.count)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                for bucket in &report.histogram {
                    let frac = (bucket.count as f32) / (max_bucket as f32);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:>9}", bucket.label))
                                .monospace()
                                .small(),
                        );
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(220.0, 12.0), Sense::hover());
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(3),
                            to_color(palette.bg_panel),
                        );
                        if frac > 0.0 {
                            let bar = egui::Rect::from_min_size(
                                rect.min,
                                vec2((rect.width() * frac).max(3.0), rect.height()),
                            );
                            ui.painter().rect_filled(
                                bar,
                                CornerRadius::same(3),
                                to_color(palette.accent),
                            );
                        }
                        ui.label(
                            RichText::new(format!("{}", bucket.count))
                                .monospace()
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    });
                }

                if !report.status_counts.is_empty() {
                    ui.add_space(6.0);
                    let codes: Vec<String> = report
                        .status_counts
                        .iter()
                        .map(|(k, v)| format!("HTTP {k}: {v}"))
                        .collect();
                    ui.label(
                        RichText::new(format!("Distribuição HTTP: {}", codes.join(" · ")))
                            .monospace()
                            .small(),
                    );
                }
                for err in &report.sample_errors {
                    ui.label(
                        RichText::new(format!("Erro: {err}"))
                            .small()
                            .color(to_color(palette.warning)),
                    );
                }
            });
    }
}

// ---------------------------------------------------------------------------
// 11. Acceptance Criteria Evidence PDF Generator Subtab
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn render_evidence_pdf_subtab(
    ui: &mut egui::Ui,
    state: &mut DevSuiteState,
    evidence_output_dir: &Path,
    palette: ThemePalette,
    action: &mut Option<DevSuiteAction>,
) {
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Pasta de destino (Configurações): {}",
                        evidence_output_dir.display()
                    ))
                    .small()
                    .color(to_color(palette.text_muted)),
                );
                if ds_secondary_button(ui, "Alterar Pasta...", true, palette).clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    *action = Some(DevSuiteAction::SetEvidenceOutputDir(dir));
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("História/ID:");
                ui.add(
                    TextEdit::singleline(&mut state.evidence_pack.story_id)
                        .desired_width(110.0)
                        .hint_text("US-142"),
                );
                ui.label("Título:");
                ui.add(
                    TextEdit::singleline(&mut state.evidence_pack.title)
                        .desired_width(240.0)
                        .hint_text("Checkout PIX"),
                );
                ui.label("Ambiente:");
                ui.add(
                    TextEdit::singleline(&mut state.evidence_pack.environment)
                        .desired_width(140.0)
                        .hint_text("Homologação"),
                );
                ui.label("Responsável:");
                ui.add(
                    TextEdit::singleline(&mut state.evidence_pack.tester)
                        .desired_width(140.0)
                        .hint_text("QA / Dev"),
                );
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("+ Critério de Aceite").clicked() {
                    let next_n = state.evidence_pack.criteria.len() + 1;
                    state.evidence_pack.criteria.push(AcceptanceCriterion {
                        code: format!("CA-{next_n:02}"),
                        title: format!("Critério {next_n}"),
                        ..AcceptanceCriterion::default()
                    });
                }
                if ds_secondary_button(
                    ui,
                    "Importar do Browser E2E",
                    state.browser_e2e_report.is_some(),
                    palette,
                )
                .clicked()
                    && let Some(rep) = &state.browser_e2e_report
                {
                    state.evidence_pack.criteria = criteria_from_browser_report(rep);
                    *action = Some(DevSuiteAction::Notice(
                        "Critérios e prints importados da última execução Browser E2E.".to_owned(),
                    ));
                }
                if ds_secondary_button(
                    ui,
                    "Importar de Testes PC/SO",
                    state.os_report.is_some(),
                    palette,
                )
                .clicked()
                    && let Some(rep) = &state.os_report
                {
                    state.evidence_pack.criteria = criteria_from_os_report(rep);
                    *action = Some(DevSuiteAction::Notice(
                        "Critérios e prints importados da última execução PC/SO.".to_owned(),
                    ));
                }
                if ds_primary_button(
                    ui,
                    if state.busy {
                        "Gerando PDF..."
                    } else {
                        "Gerar PDF de Evidências"
                    },
                    !state.busy && !state.evidence_pack.criteria.is_empty(),
                    false,
                    palette,
                )
                .clicked()
                {
                    let pack = state.evidence_pack.clone();
                    let out_dir = evidence_output_dir.to_path_buf();
                    state.spawn_job(ui.ctx().clone(), move || {
                        DevSuiteWorkerMsg::EvidencePdfDone(generate_acceptance_evidence_pdf(
                            &pack, &out_dir,
                        ))
                    });
                }
            });
        });

    if let Some(err) = &state.evidence_error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    if let Some(res) = state.evidence_result.clone() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "PDF gerado ({}/{} OK · {} print(s)): {}",
                    res.passed_criteria,
                    res.total_criteria,
                    res.copied_screenshots,
                    res.pdf_path.display()
                ))
                .small()
                .strong()
                .color(to_color(palette.success)),
            );
            if ds_secondary_button(ui, "Abrir PDF", true, palette).clicked()
                && let Err(e) = open_path_in_os(&res.pdf_path)
            {
                *action = Some(DevSuiteAction::Notice(e));
            }
            if ui.small_button("Abrir Pasta").clicked()
                && let Err(e) = open_path_in_os(&res.folder_path)
            {
                *action = Some(DevSuiteAction::Notice(e));
            }
        });
    }

    ui.add_space(6.0);
    let mut rm_idx = None;
    let mut capture_idx: Option<(usize, String)> = None;
    ScrollArea::vertical()
        .id_salt("cj_evidence_pdf_scroll")
        .show(ui, |ui| {
            for (i, crit) in state.evidence_pack.criteria.iter_mut().enumerate() {
                Frame::new()
                    .fill(to_color(palette.bg_elevated))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut crit.code)
                                    .desired_width(68.0)
                                    .hint_text("CA-01"),
                            );
                            ui.add(
                                TextEdit::singleline(&mut crit.title)
                                    .desired_width(240.0)
                                    .hint_text("Título do critério de aceite"),
                            );
                            egui::ComboBox::from_id_salt(("cj_ev_status", i))
                                .selected_text(crit.status.label())
                                .width(105.0)
                                .show_ui(ui, |ui| {
                                    for st in AcceptanceStatus::ALL {
                                        ui.selectable_value(&mut crit.status, st, st.label());
                                    }
                                });
                            if ui.small_button("Tirar Print da Tela").clicked() {
                                capture_idx = Some((i, crit.code.clone()));
                            }
                            if ui.small_button("Anexar PNG...").clicked()
                                && let Some(file) = rfd::FileDialog::new()
                                    .add_filter("Imagens", &["png", "jpg", "jpeg"])
                                    .pick_file()
                            {
                                crit.screenshot_path = Some(file);
                            }
                            if ui.small_button("X").clicked() {
                                rm_idx = Some(i);
                            }
                        });
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut crit.expected_behavior)
                                    .desired_width(300.0)
                                    .hint_text("Comportamento esperado"),
                            );
                            ui.add(
                                TextEdit::singleline(&mut crit.actual_notes)
                                    .desired_width(240.0)
                                    .hint_text("Observações / resultado real"),
                            );
                        });
                        let img_label = crit.screenshot_path.as_ref().map_or_else(
                            || "Sem print anexado".to_owned(),
                            |p| format!("Print anexado: {}", p.display()),
                        );
                        ui.label(
                            RichText::new(img_label)
                                .small()
                                .color(to_color(if crit.screenshot_path.is_some() {
                                    palette.success
                                } else {
                                    palette.text_muted
                                })),
                        );
                    });
                ui.add_space(4.0);
            }
        });

    if let Some((idx, code)) = capture_idx {
        let dir = evidence_output_dir.join("_capturas_temp");
        state.spawn_job(ui.ctx().clone(), move || {
            DevSuiteWorkerMsg::EvidenceCaptureDone {
                criterion_idx: idx,
                result: capture_screen_png(&dir, &code),
            }
        });
    }
    if let Some(i) = rm_idx {
        state.evidence_pack.criteria.remove(i);
    }
}
