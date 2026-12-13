pub mod code_quality;
pub mod database;
pub mod devtools;
pub mod docker_ports;
pub mod pro_ide;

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
pub use pro_ide::{
    E2eFlowReport, E2eFlowStep, E2eStepKind, E2eStepResult, GitHubIssue, GitHubPr, GitHubRepoSlug,
    RenameApplySummary, RenamePreviewHit, apply_symbol_rename, checkout_github_pr,
    detect_github_repo, fetch_github_issues, fetch_github_prs, parse_github_remote_url,
    preview_symbol_rename, run_e2e_flow,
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
}
