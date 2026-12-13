use creatingj_http_client::HttpMethod;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct PerfTestConfig {
    pub name: String,
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body_json: String,
    pub virtual_users: usize,
    pub duration_secs: u64,
    pub ramp_up_secs: u64,
    pub think_time_ms: u64,
    pub timeout_ms: u64,
    /// 0 means accept any 2xx/3xx status code.
    pub expected_status: u16,
    /// Optional SLA threshold: maximum allowed P95 latency in ms (0 = disabled).
    pub sla_max_p95_ms: f64,
    /// Optional SLA threshold: maximum allowed error percentage (0..100, negative = disabled).
    pub sla_max_error_pct: f64,
    /// Optional SLA threshold: minimum required RPS (0 = disabled).
    pub sla_min_rps: f64,
}

impl Default for PerfTestConfig {
    fn default() -> Self {
        Self {
            name: "Teste de Carga API".to_owned(),
            method: HttpMethod::Get,
            url: "https://api-creatingj.jgnx.com.br/actuator/health".to_owned(),
            headers: vec![("Accept".to_owned(), "application/json".to_owned())],
            body_json: String::new(),
            virtual_users: 10,
            duration_secs: 10,
            ramp_up_secs: 2,
            think_time_ms: 0,
            timeout_ms: 10_000,
            expected_status: 200,
            sla_max_p95_ms: 500.0,
            sla_max_error_pct: 1.0,
            sla_min_rps: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LatencyBucket {
    pub label: String,
    pub upper_bound_ms: f64,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PerfTestReport {
    pub name: String,
    pub url: String,
    pub method: String,
    pub virtual_users: usize,
    pub elapsed_secs: f64,
    pub total_requests: usize,
    pub success_count: usize,
    pub error_count: usize,
    pub error_rate_pct: f64,
    pub rps: f64,
    pub throughput_kb_s: f64,
    pub min_ms: f64,
    pub avg_ms: f64,
    pub p50_ms: f64,
    pub p90_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub status_counts: BTreeMap<u16, usize>,
    pub histogram: Vec<LatencyBucket>,
    pub sla_passed: bool,
    pub sla_failures: Vec<String>,
    pub sample_errors: Vec<String>,
}

struct WorkerSummary {
    latencies_ms: Vec<f64>,
    success: usize,
    errors: usize,
    bytes_received: u64,
    status_counts: BTreeMap<u16, usize>,
    sample_errors: Vec<String>,
}

/// Runs a multi-VU HTTP load & performance test (JMeter/k6-grade) natively in Rust
/// with keep-alive pooling, ramp-up, dynamic variables, percentile stats, histogram, and SLA verification.
#[allow(clippy::too_many_lines)]
pub fn run_performance_test(
    config: &PerfTestConfig,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<PerfTestReport, String> {
    let url_trim = config.url.trim();
    if url_trim.is_empty() || (!url_trim.starts_with("http://") && !url_trim.starts_with("https://")) {
        return Err("Informe uma URL HTTP/HTTPS válida para o teste de performance.".to_owned());
    }
    let vus = config.virtual_users.clamp(1, 200);
    let duration_secs = config.duration_secs.clamp(1, 300);
    let ramp_up_secs = config.ramp_up_secs.min(duration_secs);
    let cancel_flag = cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false)));

    let started = Instant::now();
    let deadline = started + Duration::from_secs(duration_secs);
    let mut handles = Vec::with_capacity(vus);

    for vu_idx in 0..vus {
        let cfg = config.clone();
        let stop = Arc::clone(&cancel_flag);
        let delay_ms = if ramp_up_secs == 0 || vus <= 1 {
            0
        } else {
            (ramp_up_secs * 1_000 * (vu_idx as u64)) / ((vus - 1) as u64)
        };
        handles.push(thread::spawn(move || {
            run_vu_worker(vu_idx + 1, &cfg, delay_ms, deadline, &stop)
        }));
    }

    let mut all_latencies: Vec<f64> = Vec::new();
    let mut success_count = 0usize;
    let mut error_count = 0usize;
    let mut bytes_total = 0u64;
    let mut status_counts: BTreeMap<u16, usize> = BTreeMap::new();
    let mut sample_errors: Vec<String> = Vec::new();

    for h in handles {
        if let Ok(summary) = h.join() {
            all_latencies.extend(summary.latencies_ms);
            success_count += summary.success;
            error_count += summary.errors;
            bytes_total += summary.bytes_received;
            for (code, cnt) in summary.status_counts {
                *status_counts.entry(code).or_insert(0) += cnt;
            }
            for err in summary.sample_errors {
                if sample_errors.len() < 10 && !sample_errors.contains(&err) {
                    sample_errors.push(err);
                }
            }
        }
    }

    let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
    let total_requests = success_count + error_count;
    let error_rate_pct = if total_requests == 0 {
        0.0
    } else {
        (error_count as f64) * 100.0 / (total_requests as f64)
    };
    let rps = (total_requests as f64) / elapsed_secs;
    let throughput_kb_s = (bytes_total as f64) / 1024.0 / elapsed_secs;

    all_latencies.sort_by(f64::total_cmp);
    let (min_ms, avg_ms, p50_ms, p90_ms, p95_ms, p99_ms, max_ms) =
        compute_latency_stats(&all_latencies);
    let histogram = build_latency_histogram(&all_latencies);

    let mut sla_failures = Vec::new();
    if config.sla_max_p95_ms > 0.0 && p95_ms > config.sla_max_p95_ms {
        sla_failures.push(format!(
            "P95 {p95_ms:.1} ms excedeu limite SLA de {:.1} ms",
            config.sla_max_p95_ms
        ));
    }
    if config.sla_max_error_pct >= 0.0 && error_rate_pct > config.sla_max_error_pct {
        sla_failures.push(format!(
            "Taxa de erro {error_rate_pct:.2}% excedeu limite SLA de {:.2}%",
            config.sla_max_error_pct
        ));
    }
    if config.sla_min_rps > 0.0 && rps < config.sla_min_rps {
        sla_failures.push(format!(
            "RPS {rps:.1} abaixo do mínimo SLA de {:.1} req/s",
            config.sla_min_rps
        ));
    }

    Ok(PerfTestReport {
        name: config.name.clone(),
        url: config.url.clone(),
        method: config.method.as_str().to_owned(),
        virtual_users: vus,
        elapsed_secs,
        total_requests,
        success_count,
        error_count,
        error_rate_pct,
        rps,
        throughput_kb_s,
        min_ms,
        avg_ms,
        p50_ms,
        p90_ms,
        p95_ms,
        p99_ms,
        max_ms,
        status_counts,
        histogram,
        sla_passed: sla_failures.is_empty() && total_requests > 0,
        sla_failures,
        sample_errors,
    })
}

fn run_vu_worker(
    vu_id: usize,
    cfg: &PerfTestConfig,
    ramp_delay_ms: u64,
    deadline: Instant,
    cancel: &AtomicBool,
) -> WorkerSummary {
    if ramp_delay_ms > 0 {
        let mut waited = 0u64;
        while waited < ramp_delay_ms && !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
            let chunk = (ramp_delay_ms - waited).min(100);
            thread::sleep(Duration::from_millis(chunk));
            waited += chunk;
        }
    }

    let timeout = Duration::from_millis(cfg.timeout_ms.clamp(500, 60_000));
    let agent_cfg = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = agent_cfg.into();

    let mut summary = WorkerSummary {
        latencies_ms: Vec::new(),
        success: 0,
        errors: 0,
        bytes_received: 0,
        status_counts: BTreeMap::new(),
        sample_errors: Vec::new(),
    };
    let mut iter = 0usize;

    while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
        iter += 1;
        let url = expand_perf_vars(&cfg.url, vu_id, iter);
        let body = expand_perf_vars(&cfg.body_json, vu_id, iter);
        let req_start = Instant::now();
        let outcome = send_single_perf_request(&agent, cfg.method, &url, &cfg.headers, &body);
        let ms = req_start.elapsed().as_secs_f64() * 1_000.0;
        summary.latencies_ms.push(ms);

        match outcome {
            Ok((status, bytes)) => {
                *summary.status_counts.entry(status).or_insert(0) += 1;
                summary.bytes_received += bytes;
                let ok = if cfg.expected_status > 0 {
                    status == cfg.expected_status
                } else {
                    (200..400).contains(&status)
                };
                if ok {
                    summary.success += 1;
                } else {
                    summary.errors += 1;
                    if summary.sample_errors.len() < 5 {
                        summary.sample_errors.push(format!("HTTP {status} em {url}"));
                    }
                }
            }
            Err(err) => {
                summary.errors += 1;
                if summary.sample_errors.len() < 5 {
                    summary.sample_errors.push(err);
                }
            }
        }

        if cfg.think_time_ms > 0 && Instant::now() < deadline && !cancel.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(cfg.think_time_ms.min(5_000)));
        }
    }

    summary
}

fn send_single_perf_request(
    agent: &ureq::Agent,
    method: HttpMethod,
    url: &str,
    headers: &[(String, String)],
    body: &str,
) -> Result<(u16, u64), String> {
    let resp = match method {
        HttpMethod::Get => {
            let mut r = agent.get(url);
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    r = r.header(k.trim(), v.trim());
                }
            }
            r.call()
        }
        HttpMethod::Delete => {
            let mut r = agent.delete(url);
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    r = r.header(k.trim(), v.trim());
                }
            }
            r.call()
        }
        HttpMethod::Head => {
            let mut r = agent.head(url);
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    r = r.header(k.trim(), v.trim());
                }
            }
            r.call()
        }
        HttpMethod::Options => {
            let mut r = agent.options(url);
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    r = r.header(k.trim(), v.trim());
                }
            }
            r.call()
        }
        HttpMethod::Post => {
            let mut r = agent.post(url);
            let mut has_ct = false;
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    if k.eq_ignore_ascii_case("content-type") {
                        has_ct = true;
                    }
                    r = r.header(k.trim(), v.trim());
                }
            }
            if !has_ct && !body.trim().is_empty() {
                r = r.header("Content-Type", "application/json");
            }
            r.send(body)
        }
        HttpMethod::Put => {
            let mut r = agent.put(url);
            let mut has_ct = false;
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    if k.eq_ignore_ascii_case("content-type") {
                        has_ct = true;
                    }
                    r = r.header(k.trim(), v.trim());
                }
            }
            if !has_ct && !body.trim().is_empty() {
                r = r.header("Content-Type", "application/json");
            }
            r.send(body)
        }
        HttpMethod::Patch => {
            let mut r = agent.patch(url);
            let mut has_ct = false;
            for (k, v) in headers {
                if !k.trim().is_empty() {
                    if k.eq_ignore_ascii_case("content-type") {
                        has_ct = true;
                    }
                    r = r.header(k.trim(), v.trim());
                }
            }
            if !has_ct && !body.trim().is_empty() {
                r = r.header("Content-Type", "application/json");
            }
            r.send(body)
        }
    };

    match resp {
        Ok(mut r) => {
            let status = r.status().as_u16();
            let bytes = r
                .body_mut()
                .read_to_vec()
                .map_or(0, |v| v.len() as u64);
            Ok((status, bytes))
        }
        Err(e) => Err(e.to_string()),
    }
}

pub fn expand_perf_vars(input: &str, vu_id: usize, iter: usize) -> String {
    if !input.contains("{{$") {
        return input.to_owned();
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut rnd = [0u8; 4];
    let _ = getrandom::fill(&mut rnd);
    let rand_int = u32::from_le_bytes(rnd) % 100_000;
    input
        .replace("{{$vu}}", &vu_id.to_string())
        .replace("{{$iter}}", &iter.to_string())
        .replace("{{$timestamp}}", &ts.to_string())
        .replace("{{$randomInt}}", &rand_int.to_string())
        .replace("{{$uuid}}", &crate::devtools::new_uuid_v4())
}

fn compute_latency_stats(sorted: &[f64]) -> (f64, f64, f64, f64, f64, f64, f64) {
    if sorted.is_empty() {
        return (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    }
    let min_ms = sorted[0];
    let max_ms = sorted[sorted.len() - 1];
    let sum: f64 = sorted.iter().sum();
    let avg_ms = sum / (sorted.len() as f64);
    (
        min_ms,
        avg_ms,
        percentile(sorted, 50.0),
        percentile(sorted, 90.0),
        percentile(sorted, 95.0),
        percentile(sorted, 99.0),
        max_ms,
    )
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p / 100.0) * ((sorted.len() - 1) as f64)).round() as usize;
    sorted[rank.min(sorted.len() - 1)]
}

fn build_latency_histogram(sorted: &[f64]) -> Vec<LatencyBucket> {
    let bounds = [
        ("<25ms", 25.0),
        ("25-50ms", 50.0),
        ("50-100ms", 100.0),
        ("100-250ms", 250.0),
        ("250-500ms", 500.0),
        ("500-1s", 1_000.0),
        ("1-2s", 2_000.0),
        (">2s", f64::INFINITY),
    ];
    let mut counts = [0usize; 8];
    for &ms in sorted {
        for (i, (_, upper)) in bounds.iter().enumerate() {
            if ms <= *upper {
                counts[i] += 1;
                break;
            }
        }
    }
    bounds
        .iter()
        .enumerate()
        .map(|(i, (label, upper))| LatencyBucket {
            label: (*label).to_owned(),
            upper_bound_ms: *upper,
            count: counts[i],
        })
        .collect()
}

pub fn export_perf_report_json(report: &PerfTestReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_owned())
}

pub fn export_perf_report_csv(report: &PerfTestReport) -> String {
    format!(
        "name,method,url,vus,total_requests,success,errors,error_rate_pct,rps,throughput_kb_s,min_ms,avg_ms,p50_ms,p90_ms,p95_ms,p99_ms,max_ms,sla_passed\n\"{}\",{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{}\n",
        report.name.replace('"', "\"\""),
        report.method,
        report.url,
        report.virtual_users,
        report.total_requests,
        report.success_count,
        report.error_count,
        report.error_rate_pct,
        report.rps,
        report.throughput_kb_s,
        report.min_ms,
        report.avg_ms,
        report.p50_ms,
        report.p90_ms,
        report.p95_ms,
        report.p99_ms,
        report.max_ms,
        report.sla_passed
    )
}

pub fn build_ai_perf_analysis_prompt(report: &PerfTestReport) -> String {
    let statuses: Vec<String> = report
        .status_counts
        .iter()
        .map(|(k, v)| format!("HTTP {k}: {v}"))
        .collect();
    format!(
        "Atue como especialista em Engenharia de Performance e Arquitetura. Analise este relatório de teste de carga (estilo JMeter) e indique possíveis gargalos (pool de conexões, banco/índices, GC/CPU, bloqueios de I/O, cache, rate limit) e otimizações priorizadas:\n\
         - Alvo: {} {} ({} VUs por {:.1}s)\n\
         - Total: {} reqs | RPS: {:.1} req/s | Throughput: {:.1} KB/s\n\
         - Sucesso: {} | Erros: {} ({:.2}%)\n\
         - Latência (ms): min={:.1}, avg={:.1}, p50={:.1}, p90={:.1}, p95={:.1}, p99={:.1}, max={:.1}\n\
         - Status HTTP: {}\n\
         - SLA: {} {}\n\
         - Amostra de erros: {:?}",
        report.method,
        report.url,
        report.virtual_users,
        report.elapsed_secs,
        report.total_requests,
        report.rps,
        report.throughput_kb_s,
        report.success_count,
        report.error_count,
        report.error_rate_pct,
        report.min_ms,
        report.avg_ms,
        report.p50_ms,
        report.p90_ms,
        report.p95_ms,
        report.p99_ms,
        report.max_ms,
        statuses.join(", "),
        if report.sla_passed { "APROVADO" } else { "REPROVADO" },
        report.sla_failures.join("; "),
        report.sample_errors
    )
}
