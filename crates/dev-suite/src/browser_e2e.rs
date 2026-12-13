use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserStepKind {
    Navigate,
    SetViewport,
    Click,
    Fill,
    PressKey,
    WaitForVisible,
    AssertVisible,
    AssertText,
    AssertUrl,
    Screenshot,
    EvalJs,
}

impl BrowserStepKind {
    pub const ALL: [Self; 11] = [
        Self::Navigate,
        Self::SetViewport,
        Self::Click,
        Self::Fill,
        Self::PressKey,
        Self::WaitForVisible,
        Self::AssertVisible,
        Self::AssertText,
        Self::AssertUrl,
        Self::Screenshot,
        Self::EvalJs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Navigate => "Navegar (goto)",
            Self::SetViewport => "Viewport (WxH)",
            Self::Click => "Clicar (click)",
            Self::Fill => "Preencher (fill)",
            Self::PressKey => "Tecla (press)",
            Self::WaitForVisible => "Aguardar Visível",
            Self::AssertVisible => "Assert Visível",
            Self::AssertText => "Assert Texto",
            Self::AssertUrl => "Assert URL",
            Self::Screenshot => "Screenshot PNG",
            Self::EvalJs => "Avaliar JS",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserE2eStep {
    pub name: String,
    pub kind: BrowserStepKind,
    /// URL for `Navigate`/`AssertUrl`, Playwright-style locator (`css=`, `text=`, `testid=`, `role=`, `label=`, `xpath=`),
    /// `WxH` for `SetViewport`, or JS expression for `EvalJs`.
    pub locator_or_target: String,
    /// Value to type (`Fill`), key name (`PressKey`), expected text (`AssertText`), or screenshot tag.
    pub value: String,
    pub timeout_ms: u64,
}

impl Default for BrowserE2eStep {
    fn default() -> Self {
        Self {
            name: "Abrir aplicação".to_owned(),
            kind: BrowserStepKind::Navigate,
            locator_or_target: "http://localhost:4200".to_owned(),
            value: String::new(),
            timeout_ms: 8_000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserStepTrace {
    pub step_name: String,
    pub kind: BrowserStepKind,
    pub passed: bool,
    pub elapsed_ms: u128,
    pub detail: String,
    pub screenshot_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct BrowserE2eReport {
    pub browser_binary: String,
    pub headless: bool,
    pub traces: Vec<BrowserStepTrace>,
    pub console_errors: Vec<String>,
    pub page_errors: Vec<String>,
    pub network_failures: Vec<String>,
    pub total_ms: u128,
}

impl BrowserE2eReport {
    pub fn passed_count(&self) -> usize {
        self.traces.iter().filter(|t| t.passed).count()
    }

    pub fn all_passed(&self) -> bool {
        !self.traces.is_empty() && self.traces.iter().all(|t| t.passed)
    }
}

/// Detects an installed Chromium-family browser (Edge, Chrome, Brave, Chromium) on the user's machine.
pub fn detect_installed_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(custom) = std::env::var("CREATINGJ_BROWSER_PATH") {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    #[cfg(windows)]
    {
        for base in [
            std::env::var("PROGRAMFILES").ok(),
            std::env::var("PROGRAMFILES(X86)").ok(),
            std::env::var("LOCALAPPDATA").ok(),
        ]
        .into_iter()
        .flatten()
        {
            candidates.push(Path::new(&base).join(r"Microsoft\Edge\Application\msedge.exe"));
            candidates.push(Path::new(&base).join(r"Google\Chrome\Application\chrome.exe"));
            candidates.push(
                Path::new(&base).join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        ));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for bin in [
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/microsoft-edge",
            "/usr/bin/brave",
        ] {
            candidates.push(PathBuf::from(bin));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Translates Playwright-style locators (`css=`, `testid=`, `text=`, `role=button[name=...]`, `label=`, `xpath=`)
/// into a self-contained JS resolver returning the matched visible `HTMLElement` or null.
pub fn build_locator_resolver_js(locator: &str) -> String {
    let raw = locator.trim();
    if let Some(tid) = raw.strip_prefix("testid=") {
        let sel = format!("[data-testid={}]", json!(tid.trim()));
        return format!("document.querySelector({})", json!(sel));
    }
    if let Some(css) = raw.strip_prefix("css=") {
        return format!("document.querySelector({})", json!(css.trim()));
    }
    if let Some(xpath) = raw.strip_prefix("xpath=") {
        return format!(
            "document.evaluate({}, document, null, XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue",
            json!(xpath.trim())
        );
    }
    if let Some(text) = raw.strip_prefix("text=") {
        let needle = json!(text.trim().to_lowercase());
        return format!(
            "Array.from(document.querySelectorAll('a,button,label,h1,h2,h3,h4,p,span,div,li,td,th')).find(el => el.offsetParent !== null && (el.innerText || el.textContent || '').toLowerCase().includes({needle})) || null"
        );
    }
    if let Some(lbl) = raw.strip_prefix("label=") {
        let needle = json!(lbl.trim().to_lowercase());
        return format!(
            "(() => {{ const l = Array.from(document.querySelectorAll('label')).find(el => (el.innerText || '').toLowerCase().includes({needle})); if (!l) return null; if (l.htmlFor) return document.getElementById(l.htmlFor); return l.querySelector('input,textarea,select'); }})()"
        );
    }
    if let Some(role_spec) = raw.strip_prefix("role=") {
        let (role_name, acc_name) = parse_role_spec(role_spec);
        let role_js = json!(role_name);
        let name_js = json!(acc_name.to_lowercase());
        return format!(
            "(() => {{ const role = {role_js}; const want = {name_js}; const tagMap = {{ button: 'button,[role=button],input[type=submit]', link: 'a[href],[role=link]', textbox: 'input:not([type=hidden]):not([type=checkbox]):not([type=radio]),textarea,[role=textbox]', heading: 'h1,h2,h3,h4,h5,h6,[role=heading]', checkbox: 'input[type=checkbox],[role=checkbox]' }}; const sel = tagMap[role] || ('[role=\"' + role + '\"]'); return Array.from(document.querySelectorAll(sel)).find(el => {{ if (el.offsetParent === null) return false; if (!want) return true; const t = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.value || '').toLowerCase(); return t.includes(want); }}) || null; }})()"
        );
    }
    format!("document.querySelector({})", json!(raw))
}

fn parse_role_spec(spec: &str) -> (String, String) {
    let trimmed = spec.trim();
    if let Some(idx) = trimmed.find('[') {
        let role = trimmed[..idx].trim().to_lowercase();
        let rest = &trimmed[idx + 1..];
        let inner = rest.trim_end_matches(']');
        let name = inner
            .split_once('=')
            .map_or("", |(_, v)| v.trim().trim_matches('"').trim_matches('\''))
            .to_owned();
        (role, name)
    } else {
        (trimmed.to_lowercase(), String::new())
    }
}

/// Runs a Playwright-inspired multi-step Browser E2E suite directly via Chrome `DevTools` Protocol (CDP)
/// with auto-waiting locators, console/exception/network capture, and PNG screenshots.
#[allow(clippy::too_many_lines)]
pub fn run_browser_e2e_suite(
    steps: &[BrowserE2eStep],
    headless: bool,
    workspace_root: Option<&Path>,
) -> Result<BrowserE2eReport, String> {
    if steps.is_empty() {
        return Err("Adicione pelo menos 1 passo ao fluxo E2E de navegador.".to_owned());
    }
    let browser_path = detect_installed_browser().ok_or_else(|| {
        "Nenhum navegador Chromium (Edge, Chrome ou Brave) encontrado. Defina CREATINGJ_BROWSER_PATH."
            .to_owned()
    })?;

    let port = find_free_local_port()?;
    let stamp = unix_now_ms();
    let profile_dir = std::env::temp_dir().join(format!("creatingj_cdp_{stamp}"));
    let _ = fs::create_dir_all(&profile_dir);
    let traces_dir = workspace_root
        .map_or_else(|| std::env::temp_dir().join("creatingj-e2e-traces"), |r| {
            r.join(".creatingj").join("e2e-traces")
        });
    let _ = fs::create_dir_all(&traces_dir);

    let mut child = spawn_browser_cdp(&browser_path, port, &profile_dir, headless)?;
    let started_all = Instant::now();

    let result = (|| -> Result<BrowserE2eReport, String> {
        let ws_url = wait_for_cdp_page_ws(port, Duration::from_secs(10))?;
        let mut cdp = CdpClient::connect(&ws_url)?;
        let _ = cdp.send_cmd("Page.enable", &json!({}));
        let _ = cdp.send_cmd("Runtime.enable", &json!({}));
        let _ = cdp.send_cmd("Network.enable", &json!({}));

        let mut traces = Vec::with_capacity(steps.len());
        for (idx, step) in steps.iter().enumerate() {
            let step_start = Instant::now();
            let timeout = Duration::from_millis(step.timeout_ms.clamp(500, 30_000));
            let (passed, detail, screenshot_path) =
                execute_browser_step(&mut cdp, step, timeout, &traces_dir, idx + 1);
            traces.push(BrowserStepTrace {
                step_name: step.name.clone(),
                kind: step.kind,
                passed,
                elapsed_ms: step_start.elapsed().as_millis(),
                detail,
                screenshot_path,
            });
            if !passed {
                break;
            }
        }

        Ok(BrowserE2eReport {
            browser_binary: browser_path.display().to_string(),
            headless,
            traces,
            console_errors: cdp.console_errors,
            page_errors: cdp.page_errors,
            network_failures: cdp.network_failures,
            total_ms: started_all.elapsed().as_millis(),
        })
    })();

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&profile_dir);
    result
}

/// Builds an actionable AI debug prompt from a Browser E2E report.
pub fn build_ai_e2e_debug_prompt(report: &BrowserE2eReport) -> String {
    let mut out = format!(
        "Analise esta execução E2E de navegador ({} ms, {}/{} passos OK) e proponha a correção exata:\n\n",
        report.total_ms,
        report.passed_count(),
        report.traces.len()
    );
    for (idx, t) in report.traces.iter().enumerate() {
        let mark = if t.passed { "PASS" } else { "FAIL" };
        let _ = writeln!(
            out,
            "{}. [{}] {} ({}) - {} ms: {}",
            idx + 1,
            mark,
            t.step_name,
            t.kind.label(),
            t.elapsed_ms,
            t.detail
        );
    }
    if !report.console_errors.is_empty() {
        out.push_str("\nErros de Console JS:\n");
        for e in report.console_errors.iter().take(8) {
            let _ = writeln!(out, "- {e}");
        }
    }
    if !report.page_errors.is_empty() {
        out.push_str("\nExceções não tratadas na página:\n");
        for e in report.page_errors.iter().take(8) {
            let _ = writeln!(out, "- {e}");
        }
    }
    if !report.network_failures.is_empty() {
        out.push_str("\nFalhas de Rede:\n");
        for e in report.network_failures.iter().take(8) {
            let _ = writeln!(out, "- {e}");
        }
    }
    out
}

#[allow(clippy::too_many_lines)]
fn execute_browser_step(
    cdp: &mut CdpClient,
    step: &BrowserE2eStep,
    timeout: Duration,
    traces_dir: &Path,
    step_num: usize,
) -> (bool, String, Option<PathBuf>) {
    match step.kind {
        BrowserStepKind::Navigate => {
            let url = step.locator_or_target.trim();
            if url.is_empty() {
                return (false, "URL vazia.".to_owned(), None);
            }
            if let Err(e) = cdp.send_cmd("Page.navigate", &json!({ "url": url })) {
                return (false, format!("Erro Page.navigate: {e}"), None);
            }
            let ready = wait_until(timeout, || {
                cdp.eval_string("document.readyState")
                    .is_ok_and(|s| s == "complete" || s == "interactive")
            });
            let current_url = cdp.eval_string("window.location.href").unwrap_or_default();
            if ready {
                (true, format!("Carregado: {current_url}"), None)
            } else {
                (
                    false,
                    format!("Timeout aguardando carregamento de {url}"),
                    None,
                )
            }
        }
        BrowserStepKind::SetViewport => {
            let (w, h) = parse_viewport(&step.locator_or_target);
            match cdp.send_cmd(
                "Emulation.setDeviceMetricsOverride",
                &json!({
                    "width": w,
                    "height": h,
                    "deviceScaleFactor": 1,
                    "mobile": w <= 500
                }),
            ) {
                Ok(_) => (true, format!("Viewport ajustado para {w}x{h}"), None),
                Err(e) => (false, format!("Erro ao ajustar viewport: {e}"), None),
            }
        }
        BrowserStepKind::Click => {
            let resolver = build_locator_resolver_js(&step.locator_or_target);
            let js = format!(
                "(() => {{ const el = {resolver}; if (!el || el.offsetParent === null) return 'NOT_READY'; el.scrollIntoView({{block:'center'}}); el.click(); return 'OK'; }})()"
            );
            if wait_until(timeout, || cdp.eval_string(&js).is_ok_and(|v| v == "OK")) {
                (true, format!("Clicado: {}", step.locator_or_target), None)
            } else {
                (
                    false,
                    format!(
                        "Elemento não encontrado/visível para clique: {}",
                        step.locator_or_target
                    ),
                    None,
                )
            }
        }
        BrowserStepKind::Fill => {
            let resolver = build_locator_resolver_js(&step.locator_or_target);
            let val = json!(step.value);
            let js = format!(
                "(() => {{ const el = {resolver}; if (!el || el.offsetParent === null) return 'NOT_READY'; el.focus(); const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')?.set || Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, 'value')?.set; if (setter) setter.call(el, {val}); else el.value = {val}; el.dispatchEvent(new Event('input', {{bubbles:true}})); el.dispatchEvent(new Event('change', {{bubbles:true}})); return 'OK'; }})()"
            );
            if wait_until(timeout, || cdp.eval_string(&js).is_ok_and(|v| v == "OK")) {
                (
                    true,
                    format!("Preenchido: {}", step.locator_or_target),
                    None,
                )
            } else {
                (
                    false,
                    format!(
                        "Campo não encontrado para preenchimento: {}",
                        step.locator_or_target
                    ),
                    None,
                )
            }
        }
        BrowserStepKind::PressKey => {
            let key = if step.value.trim().is_empty() {
                "Enter"
            } else {
                step.value.trim()
            };
            let js = format!(
                "(() => {{ const el = document.activeElement || document.body; el.dispatchEvent(new KeyboardEvent('keydown', {{key: {}, bubbles: true}})); el.dispatchEvent(new KeyboardEvent('keyup', {{key: {}, bubbles: true}})); if ({} === 'Enter' && el.form) el.form.requestSubmit(); return 'OK'; }})()",
                json!(key),
                json!(key),
                json!(key)
            );
            match cdp.eval_string(&js) {
                Ok(_) => (true, format!("Tecla enviada: {key}"), None),
                Err(e) => (false, format!("Erro PressKey: {e}"), None),
            }
        }
        BrowserStepKind::WaitForVisible | BrowserStepKind::AssertVisible => {
            let resolver = build_locator_resolver_js(&step.locator_or_target);
            let js = format!(
                "(() => {{ const el = {resolver}; return (el && el.offsetParent !== null) ? 'VISIBLE' : 'HIDDEN'; }})()"
            );
            if wait_until(timeout, || {
                cdp.eval_string(&js).is_ok_and(|v| v == "VISIBLE")
            }) {
                (true, format!("Visível: {}", step.locator_or_target), None)
            } else {
                (
                    false,
                    format!("Elemento não ficou visível: {}", step.locator_or_target),
                    None,
                )
            }
        }
        BrowserStepKind::AssertText => {
            let resolver = if step.locator_or_target.trim().is_empty() {
                "document.body".to_owned()
            } else {
                build_locator_resolver_js(&step.locator_or_target)
            };
            let want = step.value.trim();
            let js = format!(
                "(() => {{ const el = {resolver}; return el ? (el.innerText || el.textContent || '') : ''; }})()"
            );
            let mut last_seen = String::new();
            let ok = wait_until(timeout, || {
                if let Ok(txt) = cdp.eval_string(&js) {
                    last_seen = txt;
                    return last_seen.contains(want);
                }
                false
            });
            if ok {
                (true, format!("Texto confirmado: '{want}'"), None)
            } else {
                let preview: String = last_seen.trim().chars().take(120).collect();
                (
                    false,
                    format!("Texto '{want}' não encontrado (atual: '{preview}')"),
                    None,
                )
            }
        }
        BrowserStepKind::AssertUrl => {
            let want = step.locator_or_target.trim();
            let mut actual = String::new();
            let ok = wait_until(timeout, || {
                if let Ok(u) = cdp.eval_string("window.location.href") {
                    actual = u;
                    return actual.contains(want);
                }
                false
            });
            if ok {
                (true, format!("URL válida: {actual}"), None)
            } else {
                (
                    false,
                    format!("URL esperada contendo '{want}', atual '{actual}'"),
                    None,
                )
            }
        }
        BrowserStepKind::Screenshot => {
            let tag = if step.value.trim().is_empty() {
                format!("step_{step_num}")
            } else {
                step.value
                    .trim()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect()
            };
            match cdp.send_cmd("Page.captureScreenshot", &json!({ "format": "png" })) {
                Ok(res) => {
                    let b64 = res
                        .get("data")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    match STANDARD.decode(b64) {
                        Ok(bytes) => {
                            let file = traces_dir.join(format!("{tag}_{}.png", unix_now_ms()));
                            match fs::write(&file, bytes) {
                                Ok(()) => (
                                    true,
                                    format!("Screenshot salvo em {}", file.display()),
                                    Some(file),
                                ),
                                Err(e) => (false, format!("Erro ao gravar PNG: {e}"), None),
                            }
                        }
                        Err(e) => (false, format!("Erro Base64 screenshot: {e}"), None),
                    }
                }
                Err(e) => (false, format!("Erro Page.captureScreenshot: {e}"), None),
            }
        }
        BrowserStepKind::EvalJs => match cdp.eval_string(&step.locator_or_target) {
            Ok(out) => {
                let want = step.value.trim();
                let ok = want.is_empty() || out.contains(want);
                (ok, format!("Retorno JS: {out}"), None)
            }
            Err(e) => (false, format!("Erro JS: {e}"), None),
        },
    }
}

fn parse_viewport(raw: &str) -> (u32, u32) {
    let low = raw.trim().to_lowercase();
    if low == "mobile" {
        return (390, 844);
    }
    if low == "tablet" {
        return (768, 1024);
    }
    if let Some((w, h)) = low.split_once('x')
        && let (Ok(wi), Ok(hi)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>())
    {
        return (wi.clamp(320, 3840), hi.clamp(320, 2160));
    }
    (1440, 900)
}

fn wait_until<F>(timeout: Duration, mut pred: F) -> bool
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        if pred() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(120));
    }
}

fn find_free_local_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Falha ao alocar porta local para CDP: {e}"))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| format!("Falha ao ler porta local: {e}"))
}

fn spawn_browser_cdp(
    browser_path: &Path,
    port: u16,
    profile_dir: &Path,
    headless: bool,
) -> Result<Child, String> {
    let mut cmd = Command::new(browser_path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-gpu")
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if headless {
        cmd.arg("--headless=new");
    }
    cmd.spawn()
        .map_err(|e| format!("Falha ao iniciar navegador para E2E CDP: {e}"))
}

fn wait_for_cdp_page_ws(port: u16, timeout: Duration) -> Result<String, String> {
    let url = format!("http://127.0.0.1:{port}/json/list");
    let deadline = Instant::now() + timeout;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    while Instant::now() < deadline {
        if let Ok(mut resp) = agent.get(&url).call()
            && resp.status().as_u16() == 200
            && let Ok(text) = resp.body_mut().read_to_string()
            && let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text)
        {
            for item in items {
                if item.get("type").and_then(Value::as_str) == Some("page")
                    && let Some(ws) = item.get("webSocketDebuggerUrl").and_then(Value::as_str)
                {
                    return Ok(ws.to_owned());
                }
            }
        }
        thread::sleep(Duration::from_millis(150));
    }
    Err("Timeout aguardando navegador abrir porta CDP (DevTools).".to_owned())
}

// ---------------------------------------------------------------------------
// Minimal zero-dependency RFC 6455 WebSocket CDP client over loopback TcpStream
// ---------------------------------------------------------------------------

struct CdpClient {
    stream: TcpStream,
    next_id: u64,
    console_errors: Vec<String>,
    page_errors: Vec<String>,
    network_failures: Vec<String>,
}

impl CdpClient {
    fn connect(ws_url: &str) -> Result<Self, String> {
        let rest = ws_url
            .strip_prefix("ws://")
            .ok_or_else(|| format!("URL CDP inválida: {ws_url}"))?;
        let (host_port, path) = rest
            .split_once('/')
            .map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
        let mut stream = TcpStream::connect(host_port)
            .map_err(|e| format!("Falha ao conectar socket CDP {host_port}: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));

        let mut key_bytes = [0u8; 16];
        getrandom::fill(&mut key_bytes).map_err(|e| format!("Falha RNG: {e}"))?;
        let sec_key = STANDARD.encode(key_bytes);

        let handshake = format!(
            "GET {path} HTTP/1.1\r\nHost: {host_port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {sec_key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .map_err(|e| format!("Erro handshake CDP: {e}"))?;
        stream
            .flush()
            .map_err(|e| format!("Erro flush handshake CDP: {e}"))?;

        let mut reader = BufReader::new(
            stream
                .try_clone()
                .map_err(|e| format!("Erro clone TCP CDP: {e}"))?,
        );
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .map_err(|e| format!("Erro resposta handshake CDP: {e}"))?;
        if !status_line.contains("101") {
            return Err(format!("Handshake CDP recusado: {}", status_line.trim()));
        }
        let mut hdr = String::new();
        loop {
            hdr.clear();
            let n = reader
                .read_line(&mut hdr)
                .map_err(|e| format!("Erro headers CDP: {e}"))?;
            if n == 0 || hdr == "\r\n" || hdr == "\n" {
                break;
            }
        }

        Ok(Self {
            stream,
            next_id: 1,
            console_errors: Vec::new(),
            page_errors: Vec::new(),
            network_failures: Vec::new(),
        })
    }

    fn eval_string(&mut self, expression: &str) -> Result<String, String> {
        let res = self.send_cmd(
            "Runtime.evaluate",
            &json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true
            }),
        )?;
        if let Some(exc) = res.get("exceptionDetails") {
            return Err(format!("JS Exception: {exc}"));
        }
        let val = res.pointer("/result/value");
        Ok(match val {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        })
    }

    fn send_cmd(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({ "id": id, "method": method, "params": params }).to_string();
        write_ws_text_frame(&mut self.stream, &payload)?;

        for _ in 0..120 {
            let text = read_ws_text_frame(&mut self.stream)?;
            let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(err) = msg.get("error") {
                    return Err(err.to_string());
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
            self.capture_cdp_event(&msg);
        }
        Err(format!("Timeout esperando resposta CDP para {method}"))
    }

    fn capture_cdp_event(&mut self, msg: &Value) {
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return;
        };
        match method {
            "Runtime.consoleAPICalled" => {
                if msg.pointer("/params/type").and_then(Value::as_str) == Some("error") {
                    let txt = msg
                        .pointer("/params/args/0/value")
                        .and_then(Value::as_str)
                        .unwrap_or("console.error")
                        .to_owned();
                    if self.console_errors.len() < 30 {
                        self.console_errors.push(txt);
                    }
                }
            }
            "Runtime.exceptionThrown" => {
                let txt = msg
                    .pointer("/params/exceptionDetails/text")
                    .and_then(Value::as_str)
                    .unwrap_or("Uncaught page exception")
                    .to_owned();
                if self.page_errors.len() < 30 {
                    self.page_errors.push(txt);
                }
            }
            "Network.loadingFailed" => {
                let err = msg
                    .pointer("/params/errorText")
                    .and_then(Value::as_str)
                    .unwrap_or("net::ERR_FAILED");
                if self.network_failures.len() < 30 {
                    self.network_failures.push(err.to_owned());
                }
            }
            _ => {}
        }
    }
}

fn write_ws_text_frame(stream: &mut TcpStream, text: &str) -> Result<(), String> {
    let payload = text.as_bytes();
    let mut header = Vec::with_capacity(14);
    header.push(0x81); // FIN + text opcode
    let len = payload.len();
    if len < 126 {
        header.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        header.push(0x80 | 0x7E);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 0x7F);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    getrandom::fill(&mut mask).map_err(|e| format!("Falha mask WS: {e}"))?;
    header.extend_from_slice(&mask);

    let mut masked = Vec::with_capacity(len);
    for (i, b) in payload.iter().enumerate() {
        masked.push(b ^ mask[i % 4]);
    }
    stream
        .write_all(&header)
        .and_then(|()| stream.write_all(&masked))
        .and_then(|()| stream.flush())
        .map_err(|e| format!("Erro envio frame CDP: {e}"))
}

fn read_ws_text_frame(stream: &mut TcpStream) -> Result<String, String> {
    loop {
        let mut hdr = [0u8; 2];
        stream
            .read_exact(&mut hdr)
            .map_err(|e| format!("Erro leitura frame CDP: {e}"))?;
        let opcode = hdr[0] & 0x0F;
        let masked = (hdr[1] & 0x80) != 0;
        let mut len = u64::from(hdr[1] & 0x7F);
        if len == 126 {
            let mut ext = [0u8; 2];
            stream
                .read_exact(&mut ext)
                .map_err(|e| format!("Erro len16 CDP: {e}"))?;
            len = u64::from(u16::from_be_bytes(ext));
        } else if len == 127 {
            let mut ext = [0u8; 8];
            stream
                .read_exact(&mut ext)
                .map_err(|e| format!("Erro len64 CDP: {e}"))?;
            len = u64::from_be_bytes(ext);
        }
        let mut mask_key = [0u8; 4];
        if masked {
            stream
                .read_exact(&mut mask_key)
                .map_err(|e| format!("Erro mask CDP: {e}"))?;
        }
        if len > 16 * 1024 * 1024 {
            return Err("Frame CDP excede 16 MB.".to_owned());
        }
        let mut buf = vec![0u8; len as usize];
        stream
            .read_exact(&mut buf)
            .map_err(|e| format!("Erro payload CDP: {e}"))?;
        if masked {
            for (i, b) in buf.iter_mut().enumerate() {
                *b ^= mask_key[i % 4];
            }
        }
        match opcode {
            0x1 => {
                return String::from_utf8(buf)
                    .map_err(|e| format!("Frame CDP UTF-8 inválido: {e}"));
            }
            0x8 => return Err("Navegador encerrou conexão CDP.".to_owned()),
            0x9 => {
                // Reply pong
                let mut pong = vec![0x8A, 0x80, 0, 0, 0, 0];
                let _ = stream.write_all(&pong);
                pong.clear();
            }
            _ => {}
        }
    }
}

fn unix_now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}
