pub mod arch_map;
pub mod browser_e2e;
pub mod code_quality;
pub mod database;
pub mod devtools;
pub mod diff_reviewer;
pub mod docker_ports;
pub mod docs_export;
pub mod evidence;
pub mod log_analyzer;
pub mod os_automation;
pub mod perf_tester;
pub mod pro_ide;
pub mod route_discovery;
pub mod updater;

pub use arch_map::{ArchEdge, ArchNode, ArchitectureMap, analyze_workspace_architecture};
pub use diff_reviewer::{
    DiffReviewFinding, DiffReviewReport, ReviewSeverity, apply_finding_fix,
    build_structured_diff_review_prompt, parse_diff_review_response, resolve_finding_path,
};
pub use docs_export::{
    AdrDocument, OnboardingSnapshot, build_adr_from_turn, build_edu_onboarding_prompt,
    collect_onboarding_snapshot, generate_markdown_pdf, next_adr_number, render_adr_markdown,
    save_adr_markdown, save_adr_pdf, save_onboarding_markdown, save_onboarding_pdf,
};
pub use browser_e2e::{
    BrowserE2eReport, BrowserE2eStep, BrowserStepKind, BrowserStepTrace, build_ai_e2e_debug_prompt,
    build_locator_resolver_js, detect_installed_browser, run_browser_e2e_suite,
};
pub use evidence::{
    AcceptanceCriterion, AcceptanceEvidencePack, AcceptanceStatus, GeneratedEvidenceResult,
    criteria_from_browser_report, criteria_from_os_report, generate_acceptance_evidence_pdf,
    open_path_in_os,
};
pub use os_automation::{
    OsActionKind, OsStepResult, OsTestReport, OsTestStep, OsWindowInfo, capture_screen_png,
    check_tcp_port, is_blocked_os_shortcut, list_open_windows, run_os_test_steps,
};
pub use perf_tester::{
    LatencyBucket, PerfTestConfig, PerfTestReport, build_ai_perf_analysis_prompt,
    expand_perf_vars, export_perf_report_csv, export_perf_report_json, run_performance_test,
};

pub use code_quality::{
    BookmarkItem, EnvDiffEntry, EnvEntryStatus, TodoItem, build_ai_code_review_prompt,
    is_sensitive_env_key, load_workspace_env_diff, save_workspace_env, scan_workspace_todos,
};
pub use database::{
    DbConnection, DbEngine, DbTableInfo, QueryResult, build_ai_sql_prompt, execute_query,
    export_result_csv, export_result_json, list_tables,
};
pub use devtools::{
    FreeDiffKind, FreeDiffRow, JwtDecodeResult, RegexMatchInfo, base64_decode, base64_encode,
    compute_free_diff, decode_jwt, explain_cron, format_unix_iso, new_uuid_v4, sha256_hex,
    test_regex, unix_now_secs, url_decode, url_encode,
};
pub use docker_ports::{
    DockerContainer, DockerImage, LocalPortEntry, docker_compose_action, docker_container_action,
    docker_container_logs, has_docker_compose, kill_process_by_pid, list_docker_containers,
    list_docker_images, list_local_ports,
};
pub use log_analyzer::{
    ErrorGroup, LogAnalysisReport, LogSeverity, StackFrameHit, analyze_logs_and_stacktraces,
    build_ai_log_fix_prompt,
};
pub use pro_ide::{
    E2eFlowReport, E2eFlowStep, E2eStepKind, E2eStepResult, GitHubIssue, GitHubPr, GitHubRepoSlug,
    RenameApplySummary, RenamePreviewHit, apply_symbol_rename, checkout_github_pr,
    detect_github_repo, fetch_github_issues, fetch_github_prs, parse_github_remote_url,
    preview_symbol_rename, run_e2e_flow,
};
pub use route_discovery::{DiscoveredRoute, discover_code_routes};
pub use updater::{
    DEFAULT_UPDATE_MANIFEST_URL, STUDIO_CURRENT_VERSION, UpdateCheckResult, check_for_updates,
    download_and_launch_update, is_newer_version, parse_update_manifest,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn devtools_jwt_regex_diff_cron_and_encoders_work() {
        let hdr = base64::Engine::encode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            r#"{"alg":"HS256","typ":"JWT"}"#,
        );
        let pay = base64::Engine::encode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            r#"{"sub":"joao","exp":4102444800}"#,
        );
        let decoded = decode_jwt(&format!("Bearer {hdr}.{pay}.sig")).expect("decode jwt");
        assert!(!decoded.is_expired);
        assert!(decoded.payload_pretty.contains("\"joao\""));

        let matches = test_regex(r"user_(\d+)", "id=user_42 and user_99").expect("regex");
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].groups, vec!["42".to_owned()]);

        let diff = compute_free_diff(r#"{"a":1,"b":2}"#, r#"{"a":1,"b":3}"#, true);
        assert!(diff.iter().any(|r| r.kind == FreeDiffKind::Added));

        assert!(explain_cron("*/5 * * * 1-5").contains("segunda a sexta"));
        assert_eq!(base64_decode(&base64_encode("creatingj")).unwrap(), "creatingj");
        assert_eq!(url_decode(&url_encode("a b+c")), "a b+c");
        assert_eq!(new_uuid_v4().len(), 36);
    }

    #[test]
    fn env_diff_todo_scanner_and_symbol_rename_work_in_temp_workspace() {
        let dir = std::env::temp_dir().join(format!("cj_dev_suite_{}", new_uuid_v4()));
        fs::create_dir_all(dir.join("src")).expect("mkdir");
        fs::write(dir.join(".env.example"), "PORT=8080\nJWT_SECRET=\n").expect("write example");
        fs::write(dir.join(".env"), "PORT=8093\nEXTRA_FLAG=true\n").expect("write env");
        fs::write(
            dir.join("src/main.rs"),
            "// TODO: refatorar calcTotal\nfn calcTotal() { let calcTotalExtra = 1; }\n",
        )
        .expect("write src");

        let env_diff = load_workspace_env_diff(&dir);
        assert!(env_diff
            .iter()
            .any(|e| e.key == "JWT_SECRET" && e.status == EnvEntryStatus::MissingInEnv && e.sensitive));
        assert!(env_diff
            .iter()
            .any(|e| e.key == "EXTRA_FLAG" && e.status == EnvEntryStatus::ExtraInEnv));

        let todos = scan_workspace_todos(&dir);
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].tag, "TODO");

        let hits = preview_symbol_rename(&dir, "calcTotal", "computeTotal").expect("preview");
        assert_eq!(hits.len(), 2);
        let summary = apply_symbol_rename(&dir, "calcTotal", "computeTotal").expect("apply");
        assert_eq!(summary.files_modified, 1);
        assert_eq!(summary.replacements, 2);
        let updated = fs::read_to_string(dir.join("src/main.rs")).expect("read updated");
        assert!(updated.contains("fn computeTotal()"));
        assert!(updated.contains("calcTotalExtra")); // word-boundary preserved!

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn github_slug_db_export_and_e2e_flow_work() {
        let slug = parse_github_remote_url("git@github.com:jvpgjava/CreatingJ.git").expect("ssh");
        assert_eq!(slug.owner, "jvpgjava");
        assert_eq!(slug.repo, "CreatingJ");

        let res = QueryResult {
            columns: vec!["id".to_owned(), "name".to_owned()],
            rows: vec![vec!["1".to_owned(), "Joao, Dev".to_owned()]],
            elapsed_ms: 4,
            notice: "1 linha".to_owned(),
        };
        assert!(export_result_csv(&res).contains("\"Joao, Dev\""));
        assert!(export_result_json(&res).contains("Joao, Dev"));

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let h = thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let body = r#"{"status":"UP","token":"e2e-ok"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
            }
        });
        let steps = vec![E2eFlowStep {
            name: "API Health".to_owned(),
            kind: E2eStepKind::HttpCheck,
            method: creatingj_http_client::HttpMethod::Get,
            target: format!("http://127.0.0.1:{port}/health"),
            body_json: String::new(),
            expected_status: 200,
            must_contain: "UP".to_owned(),
            capture_var: "tok".to_owned(),
            capture_expr: "res.body.token".to_owned(),
        }];
        let report = run_e2e_flow(None, &steps, &BTreeMap::new());
        let _ = h.join();
        assert_eq!(report.results.len(), 1);
        assert!(report.results[0].passed);
        assert_eq!(report.captured_vars.get("tok").map(String::as_str), Some("e2e-ok"));
    }

    #[test]
    fn discovers_routes_across_all_major_languages_and_frameworks() {
        let dir = std::env::temp_dir().join(format!("cj_routes_{}", new_uuid_v4()));
        fs::create_dir_all(dir.join("java")).expect("mkdir");
        fs::create_dir_all(dir.join("py")).expect("mkdir");
        fs::create_dir_all(dir.join("ts/app/api/orders/[id]")).expect("mkdir");
        fs::create_dir_all(dir.join("rs")).expect("mkdir");
        fs::create_dir_all(dir.join("go")).expect("mkdir");
        fs::create_dir_all(dir.join("cs")).expect("mkdir");
        fs::create_dir_all(dir.join("php")).expect("mkdir");
        fs::create_dir_all(dir.join("rb")).expect("mkdir");

        fs::write(
            dir.join("java/UserController.java"),
            "@RequestMapping(\"/api/v1/users\")\nclass UserController {\n  @GetMapping(\"/{id}\")\n  void get() {}\n  @PostMapping\n  void create() {}\n}\n",
        )
        .expect("java");
        fs::write(
            dir.join("py/items.py"),
            "router = APIRouter(prefix=\"/items\")\n@router.get(\"/{item_id}\")\ndef read(): pass\n",
        )
        .expect("py");
        fs::write(
            dir.join("ts/app/api/orders/[id]/route.ts"),
            "export async function GET() {}\nexport async function DELETE() {}\n",
        )
        .expect("next");
        fs::write(
            dir.join("rs/main.rs"),
            "Router::new().route(\"/health\", get(ok).post(ping));\n",
        )
        .expect("rs");
        fs::write(
            dir.join("go/server.go"),
            "import \"github.com/gin-gonic/gin\"\nr.GET(\"/metrics\", h)\n",
        )
        .expect("go");
        fs::write(
            dir.join("cs/ProductsController.cs"),
            "[Route(\"api/[controller]\")]\npublic class ProductsController {\n  [HttpPut(\"{id}\")]\n  public void Update() {}\n}\n",
        )
        .expect("cs");
        fs::write(
            dir.join("php/api.php"),
            "Route::patch('/billing/{id}', [BillingCtrl::class, 'update']);\n",
        )
        .expect("php");
        fs::write(dir.join("rb/routes.rb"), "get '/status', to: 'home#status'\n").expect("rb");

        let routes = discover_code_routes(&dir);
        let paths: Vec<(String, String)> = routes
            .iter()
            .map(|r| (r.method.as_str().to_owned(), r.to_api_request(1).url))
            .collect();
        assert!(paths.iter().any(|(m, u)| m == "GET" && u == "{{baseUrl}}/api/v1/users/{{id}}"));
        assert!(paths.iter().any(|(m, u)| m == "POST" && u == "{{baseUrl}}/api/v1/users"));
        assert!(paths.iter().any(|(m, u)| m == "GET" && u == "{{baseUrl}}/items/{{item_id}}"));
        assert!(paths.iter().any(|(m, u)| m == "DELETE" && u == "{{baseUrl}}/api/orders/{{id}}"));
        assert!(paths.iter().any(|(m, u)| m == "POST" && u == "{{baseUrl}}/health"));
        assert!(paths.iter().any(|(m, u)| m == "GET" && u == "{{baseUrl}}/metrics"));
        assert!(paths.iter().any(|(m, u)| m == "PUT" && u == "{{baseUrl}}/api/products/{{id}}"));
        assert!(paths.iter().any(|(m, u)| m == "PATCH" && u == "{{baseUrl}}/billing/{{id}}"));
        assert!(paths.iter().any(|(m, u)| m == "GET" && u == "{{baseUrl}}/status"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn analyzes_and_groups_logs_and_resolves_workspace_frames() {
        let dir = std::env::temp_dir().join(format!("cj_logs_{}", new_uuid_v4()));
        fs::create_dir_all(dir.join("src")).expect("mkdir");
        fs::write(
            dir.join("src/OrderService.java"),
            "class OrderService {\n  void charge() {\n    throw new NullPointerException();\n  }\n}\n",
        )
        .expect("java");

        let raw_logs = "\
2026-12-13T01:00:01Z ERROR NullPointerException: order 12345 failed
    at com.app.OrderService.charge(OrderService.java:3)
    at org.springframework.web.DispatcherServlet.doService(DispatcherServlet.java:912)
2026-12-13T01:00:05Z ERROR NullPointerException: order 98765 failed
    at com.app.OrderService.charge(OrderService.java:3)
";
        let report = analyze_logs_and_stacktraces(raw_logs, Some(&dir));
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].count, 2);
        assert!(report.workspace_frames >= 1);
        let ws_frame = report.groups[0]
            .frames
            .iter()
            .find(|f| f.in_workspace)
            .expect("workspace frame");
        assert_eq!(ws_frame.line, 3);
        let prompt = build_ai_log_fix_prompt(&report.groups[0]);
        assert!(prompt.contains("OrderService.java:3"));
        assert!(prompt.contains("throw new NullPointerException"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn analyzes_architecture_graph_detects_cycles_and_parses_update_manifests() {
        let dir = std::env::temp_dir().join(format!("cj_arch_{}", new_uuid_v4()));
        fs::create_dir_all(dir.join("src/auth")).expect("mkdir");
        fs::create_dir_all(dir.join("src/users")).expect("mkdir");
        fs::write(
            dir.join("src/auth/service.ts"),
            "import { UserRepo } from '../users/repo';\nimport axios from 'axios';\n",
        )
        .expect("a");
        fs::write(
            dir.join("src/users/repo.ts"),
            "import { AuthService } from '../auth/service';\n",
        )
        .expect("b");
        fs::write(
            dir.join("src/main.ts"),
            "import { AuthService } from './auth/service';\n",
        )
        .expect("c");

        let map = analyze_workspace_architecture(&dir);
        assert_eq!(map.nodes.len(), 3);
        assert_eq!(map.cycles.len(), 1);
        assert_eq!(map.cycles[0].len(), 2);
        assert!(map.edges.iter().any(|e| e.is_cycle));
        assert!(map.external_libs.iter().any(|(name, _)| name == "axios"));
        let _ = fs::remove_dir_all(&dir);

        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        let manifest = serde_json::json!({
            "version": "0.2.0",
            "downloadUrl": "https://creatingj.jgnx.com.br/downloads/CreatingJ-Studio-Setup.exe",
            "notes": "Mapa de Arquitetura + Auto-Updater"
        });
        let parsed = parse_update_manifest(&manifest, "0.1.0").expect("manifest");
        assert!(parsed.update_available);
        assert_eq!(parsed.latest_version, "0.2.0");
    }

    #[test]
    fn playwright_locators_os_guardrails_and_jmeter_perf_engine_work() {
        assert!(build_locator_resolver_js("testid=login-btn").contains("data-testid"));
        assert!(build_locator_resolver_js("role=button[name=\"Entrar\"]").contains("button"));
        assert!(build_locator_resolver_js("text=Dashboard").contains("dashboard"));
        assert!(build_locator_resolver_js("label=Email").contains("htmlFor"));
        assert!(build_locator_resolver_js("xpath=//h1").contains("XPathResult"));

        assert!(is_blocked_os_shortcut("alt+f4"));
        assert!(!is_blocked_os_shortcut("^c"));

        // OS input actions must be blocked unless explicit opt-in is enabled
        let blocked_report = run_os_test_steps(
            &[OsTestStep {
                name: "Clique sem opt-in".to_owned(),
                kind: OsActionKind::ClickAt,
                target: "100,100".to_owned(),
            }],
            false,
            None,
        );
        assert_eq!(blocked_report.results.len(), 1);
        assert!(!blocked_report.results[0].passed);
        assert!(blocked_report.results[0].detail.contains("Bloqueado por segurança"));

        // Local TCP server for real multi-VU JMeter load test + TCP port check
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind perf");
        let port = listener.local_addr().expect("addr").port();
        assert!(check_tcp_port(&format!("127.0.0.1:{port}"), 500).expect("tcp check"));

        let stop_srv = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_bg = std::sync::Arc::clone(&stop_srv);
        let _ = listener.set_nonblocking(true);
        let srv = thread::spawn(move || {
            while !stop_bg.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok((mut s, _)) = listener.accept() {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(200)));
                    let mut buf = [0u8; 512];
                    let _ = s.read(&mut buf);
                    let body = r#"{"ok":true}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes());
                    let _ = s.flush();
                } else {
                    thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        });

        let expanded = expand_perf_vars("https://x?vu={{$vu}}&i={{$iter}}&u={{$uuid}}", 3, 7);
        assert!(expanded.contains("vu=3&i=7&u="));

        let cfg = PerfTestConfig {
            name: "Local Perf".to_owned(),
            method: creatingj_http_client::HttpMethod::Get,
            url: format!("http://127.0.0.1:{port}/ping?vu={{{{$vu}}}}"),
            virtual_users: 3,
            duration_secs: 1,
            ramp_up_secs: 0,
            think_time_ms: 10,
            expected_status: 200,
            sla_max_p95_ms: 2_000.0,
            sla_max_error_pct: 5.0,
            sla_min_rps: 1.0,
            ..PerfTestConfig::default()
        };
        let report = run_performance_test(&cfg, None).expect("perf run");
        stop_srv.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = srv.join();

        assert!(report.total_requests >= 3);
        assert!(report.success_count >= 3);
        assert!(report.sla_passed);
        assert_eq!(report.histogram.len(), 8);
        assert!(export_perf_report_json(&report).contains("Local Perf"));
        assert!(export_perf_report_csv(&report).contains("Local Perf"));
        assert!(build_ai_perf_analysis_prompt(&report).contains("p95="));
    }

    #[test]
    fn generates_native_pdf_acceptance_evidence_with_embedded_screenshot() {
        let dir = std::env::temp_dir().join(format!("cj_evidence_{}", new_uuid_v4()));
        fs::create_dir_all(&dir).expect("mkdir");
        let img_path = dir.join("sample_screen.png");
        let img = image::RgbImage::from_fn(320, 180, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 160])
        });
        img.save(&img_path).expect("save png");

        let pack = AcceptanceEvidencePack {
            story_id: "US-142".to_owned(),
            title: "Login e Checkout PIX com validação".to_owned(),
            environment: "Homologação".to_owned(),
            tester: "João Grando".to_owned(),
            criteria: vec![
                AcceptanceCriterion {
                    code: "CA-01".to_owned(),
                    title: "Autenticação válida exibe dashboard".to_owned(),
                    expected_behavior: "Ao informar credenciais válidas, exibe painel principal.".to_owned(),
                    actual_notes: "Validado em 180 ms sem erros de console.".to_owned(),
                    status: AcceptanceStatus::Passed,
                    screenshot_path: Some(img_path),
                    captured_at: "2026-12-13T12:30:00Z".to_owned(),
                },
                AcceptanceCriterion {
                    code: "CA-02".to_owned(),
                    title: "Bloqueia saldo insuficiente".to_owned(),
                    expected_behavior: "Retorna HTTP 422 ProblemDetail.".to_owned(),
                    actual_notes: "Pendente print final.".to_owned(),
                    status: AcceptanceStatus::Pending,
                    screenshot_path: None,
                    captured_at: "2026-12-13T12:31:00Z".to_owned(),
                },
            ],
        };

        let out_dir = dir.join("saida_usuario");
        let res = generate_acceptance_evidence_pdf(&pack, &out_dir).expect("generate pdf");
        assert!(res.pdf_path.is_file());
        assert_eq!(res.copied_screenshots, 1);
        assert_eq!(res.total_criteria, 2);
        assert_eq!(res.passed_criteria, 1);

        let pdf_raw = fs::read(&res.pdf_path).expect("read pdf");
        assert!(pdf_raw.starts_with(b"%PDF-1.4\n"));
        let pdf_lossy = String::from_utf8_lossy(&pdf_raw);
        assert!(pdf_lossy.contains("/Subtype /Image"));
        assert!(pdf_lossy.contains("/Filter /DCTDecode"));
        assert!(pdf_lossy.contains("xref"));
        assert!(pdf_lossy.ends_with("%%EOF\n"));

        let _ = fs::remove_dir_all(&dir);
    }
}
