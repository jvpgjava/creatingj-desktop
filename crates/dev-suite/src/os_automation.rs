use std::fs;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn quiet_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[derive(Debug, Clone)]
pub struct OsWindowInfo {
    pub pid: u32,
    pub process_name: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsActionKind {
    CheckProcessRunning,
    CheckTcpPort,
    CaptureScreen,
    FocusWindow,
    ClickAt,
    TypeText,
    SendShortcut,
}

impl OsActionKind {
    pub const ALL: [Self; 7] = [
        Self::CheckProcessRunning,
        Self::CheckTcpPort,
        Self::CaptureScreen,
        Self::FocusWindow,
        Self::ClickAt,
        Self::TypeText,
        Self::SendShortcut,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CheckProcessRunning => "Verificar Processo",
            Self::CheckTcpPort => "Verificar Porta TCP",
            Self::CaptureScreen => "Screenshot Tela",
            Self::FocusWindow => "Focar Janela",
            Self::ClickAt => "Clicar (x,y)",
            Self::TypeText => "Digitar Texto",
            Self::SendShortcut => "Enviar Atalho",
        }
    }

    pub fn requires_input_opt_in(self) -> bool {
        matches!(
            self,
            Self::FocusWindow | Self::ClickAt | Self::TypeText | Self::SendShortcut
        )
    }
}

#[derive(Debug, Clone)]
pub struct OsTestStep {
    pub name: String,
    pub kind: OsActionKind,
    /// Process name, `host:port`, window title substring, `x,y`, text, or shortcut (`^c`, `%{TAB}`, `{ENTER}`).
    pub target: String,
}

impl Default for OsTestStep {
    fn default() -> Self {
        Self {
            name: "Verificar API local".to_owned(),
            kind: OsActionKind::CheckTcpPort,
            target: "127.0.0.1:8080".to_owned(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OsStepResult {
    pub step_name: String,
    pub kind: OsActionKind,
    pub passed: bool,
    pub elapsed_ms: u128,
    pub detail: String,
    pub artifact_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct OsTestReport {
    pub results: Vec<OsStepResult>,
    pub total_ms: u128,
}

/// Lists visible top-level desktop windows on the user's machine (read-only inspection).
pub fn list_open_windows() -> Result<Vec<OsWindowInfo>, String> {
    #[cfg(windows)]
    {
        let ps = "Get-Process | Where-Object { $_.MainWindowTitle -ne '' } | Select-Object Id,ProcessName,MainWindowTitle | ForEach-Object { \"$($_.Id)`t$($_.ProcessName)`t$($_.MainWindowTitle)\" }";
        let out = quiet_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .output()
            .map_err(|e| format!("Erro ao listar janelas do Windows: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        let mut windows = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let parts: Vec<&str> = line.splitn(3, '\t').collect();
            if parts.len() == 3
                && let Ok(pid) = parts[0].trim().parse::<u32>()
            {
                windows.push(OsWindowInfo {
                    pid,
                    process_name: parts[1].trim().to_owned(),
                    title: parts[2].trim().to_owned(),
                });
            }
        }
        Ok(windows)
    }
    #[cfg(target_os = "macos")]
    {
        let out = quiet_cmd("osascript")
            .args([
                "-e",
                "tell application \"System Events\" to get {unix id, name} of every application process whose visible is true",
            ])
            .output()
            .map_err(|e| format!("Erro osascript: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| OsWindowInfo {
                pid: 0,
                process_name: l.trim().to_owned(),
                title: l.trim().to_owned(),
            })
            .collect())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out = quiet_cmd("wmctrl")
            .args(["-lp"])
            .output()
            .map_err(|e| format!("Instale wmctrl para listar janelas no Linux: {e}"))?;
        let mut windows = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let parts: Vec<&str> = line.splitn(5, ' ').filter(|s| !s.is_empty()).collect();
            if parts.len() >= 4 {
                let pid = parts[2].parse::<u32>().unwrap_or(0);
                let title = parts.last().copied().unwrap_or_default().to_owned();
                windows.push(OsWindowInfo {
                    pid,
                    process_name: "window".to_owned(),
                    title,
                });
            }
        }
        Ok(windows)
    }
}

/// Captures a PNG screenshot of the primary screen into `save_dir`.
pub fn capture_screen_png(save_dir: &Path, label: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(save_dir).map_err(|e| format!("Erro ao criar pasta de captura: {e}"))?;
    let safe_label: String = label
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(40)
        .collect();
    let tag = if safe_label.is_empty() {
        "screen"
    } else {
        &safe_label
    };
    let dest = save_dir.join(format!("{tag}_{}.png", unix_now_ms()));

    #[cfg(windows)]
    {
        let dest_escaped = dest.display().to_string().replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \
             $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height); \
             $g = [System.Drawing.Graphics]::FromImage($bmp); \
             $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); \
             $bmp.Save('{dest_escaped}', [System.Drawing.Imaging.ImageFormat]::Png); \
             $g.Dispose(); $bmp.Dispose()"
        );
        let out = quiet_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .map_err(|e| format!("Erro ao capturar tela: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok(dest)
    }
    #[cfg(target_os = "macos")]
    {
        let out = quiet_cmd("screencapture")
            .args(["-x", &dest.display().to_string()])
            .output()
            .map_err(|e| format!("Erro screencapture: {e}"))?;
        if !out.status.success() {
            return Err("Falha ao capturar tela no macOS.".to_owned());
        }
        Ok(dest)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out = quiet_cmd("import")
            .args(["-window", "root", &dest.display().to_string()])
            .output()
            .map_err(|e| format!("Instale imagemagick (`import`) para screenshot no Linux: {e}"))?;
        if !out.status.success() {
            return Err("Falha ao capturar tela no Linux.".to_owned());
        }
        Ok(dest)
    }
}

/// Checks if a local or remote TCP port is accepting connections within `timeout_ms`.
pub fn check_tcp_port(host_port: &str, timeout_ms: u64) -> Result<bool, String> {
    let trimmed = host_port.trim();
    if trimmed.is_empty() {
        return Err("Informe host:porta (ex.: 127.0.0.1:8080).".to_owned());
    }
    let addrs: Vec<SocketAddr> = trimmed
        .to_socket_addrs()
        .map_err(|e| format!("Endereço inválido '{trimmed}': {e}"))?
        .collect();
    let timeout = Duration::from_millis(timeout_ms.clamp(100, 10_000));
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Guardrail checking whether a keyboard shortcut is potentially destructive at OS level.
pub fn is_blocked_os_shortcut(shortcut: &str) -> bool {
    let low = shortcut.trim().to_lowercase();
    low.contains("shutdown")
        || low.contains("format ")
        || low.contains("del /")
        || low.contains("rm -rf")
        || low == "%{f4}"
        || low == "alt+f4"
}

/// Executes a controlled desktop/OS test scenario with explicit opt-in guardrails for input actions.
pub fn run_os_test_steps(
    steps: &[OsTestStep],
    allow_os_input: bool,
    workspace_root: Option<&Path>,
) -> OsTestReport {
    let started = Instant::now();
    let captures_dir = workspace_root.map_or_else(
        || std::env::temp_dir().join("creatingj-os-captures"),
        |r| r.join(".creatingj").join("os-captures"),
    );
    let mut results = Vec::with_capacity(steps.len());

    for step in steps {
        let s_start = Instant::now();
        if step.kind.requires_input_opt_in() && !allow_os_input {
            results.push(OsStepResult {
                step_name: step.name.clone(),
                kind: step.kind,
                passed: false,
                elapsed_ms: 0,
                detail: "Bloqueado por segurança: marque 'Autorizar automação do PC' para ações de mouse/teclado."
                    .to_owned(),
                artifact_path: None,
            });
            continue;
        }
        let (passed, detail, artifact) = execute_os_step(step, &captures_dir);
        results.push(OsStepResult {
            step_name: step.name.clone(),
            kind: step.kind,
            passed,
            elapsed_ms: s_start.elapsed().as_millis(),
            detail,
            artifact_path: artifact,
        });
    }

    OsTestReport {
        results,
        total_ms: started.elapsed().as_millis(),
    }
}

fn execute_os_step(step: &OsTestStep, captures_dir: &Path) -> (bool, String, Option<PathBuf>) {
    match step.kind {
        OsActionKind::CheckTcpPort => match check_tcp_port(&step.target, 1_500) {
            Ok(true) => (true, format!("Porta acessível: {}", step.target), None),
            Ok(false) => (false, format!("Porta fechada/inacessível: {}", step.target), None),
            Err(e) => (false, e, None),
        },
        OsActionKind::CheckProcessRunning => {
            let want = step.target.trim().to_lowercase();
            if want.is_empty() {
                return (false, "Informe o nome do processo ou janela.".to_owned(), None);
            }
            match list_open_windows() {
                Ok(wins) => {
                    if let Some(w) = wins.iter().find(|w| {
                        w.process_name.to_lowercase().contains(&want)
                            || w.title.to_lowercase().contains(&want)
                    }) {
                        (
                            true,
                            format!("Ativo: {} (PID {}) — {}", w.process_name, w.pid, w.title),
                            None,
                        )
                    } else {
                        (
                            false,
                            format!("Nenhuma janela/processo contendo '{want}' encontrado."),
                            None,
                        )
                    }
                }
                Err(e) => (false, e, None),
            }
        }
        OsActionKind::CaptureScreen => match capture_screen_png(captures_dir, &step.name) {
            Ok(path) => (
                true,
                format!("Screenshot salvo em {}", path.display()),
                Some(path),
            ),
            Err(e) => (false, e, None),
        },
        OsActionKind::FocusWindow => focus_window_native(&step.target),
        OsActionKind::ClickAt => click_at_native(&step.target),
        OsActionKind::TypeText => send_keys_native(&step.target, false),
        OsActionKind::SendShortcut => {
            if is_blocked_os_shortcut(&step.target) {
                return (
                    false,
                    "Atalho bloqueado pela política de segurança da IDE.".to_owned(),
                    None,
                );
            }
            send_keys_native(&step.target, true)
        }
    }
}

fn focus_window_native(title_fragment: &str) -> (bool, String, Option<PathBuf>) {
    let frag = title_fragment.trim();
    if frag.is_empty() {
        return (false, "Informe parte do título da janela.".to_owned(), None);
    }
    #[cfg(windows)]
    {
        let esc = frag.replace('\'', "''");
        let ps = format!(
            "$ws = New-Object -ComObject WScript.Shell; if ($ws.AppActivate('{esc}')) {{ Write-Output 'OK' }} else {{ exit 1 }}"
        );
        match quiet_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
        {
            Ok(o) if o.status.success() => (true, format!("Janela focada: {frag}"), None),
            Ok(_) => (false, format!("Janela '{frag}' não encontrada."), None),
            Err(e) => (false, format!("Erro ao focar janela: {e}"), None),
        }
    }
    #[cfg(not(windows))]
    {
        (
            false,
            format!("Foco de janela '{frag}' disponível nativamente no Windows."),
            None,
        )
    }
}

fn click_at_native(coords: &str) -> (bool, String, Option<PathBuf>) {
    let Some((x_s, y_s)) = coords.split_once(',') else {
        return (false, "Informe coordenadas no formato x,y (ex.: 640,420).".to_owned(), None);
    };
    let (Ok(x), Ok(y)) = (x_s.trim().parse::<i32>(), y_s.trim().parse::<i32>()) else {
        return (false, "Coordenadas x,y inválidas.".to_owned(), None);
    };
    #[cfg(windows)]
    {
        let ps = format!(
            "Add-Type -MemberDefinition '[DllImport(\"user32.dll\")] public static extern bool SetCursorPos(int X, int Y); [DllImport(\"user32.dll\")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);' -Name U32 -Namespace CjOs; \
             [CjOs.U32]::SetCursorPos({x}, {y}) | Out-Null; \
             [CjOs.U32]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero); \
             [CjOs.U32]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)"
        );
        match quiet_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
        {
            Ok(o) if o.status.success() => (true, format!("Clique executado em ({x}, {y})"), None),
            Ok(o) => (false, String::from_utf8_lossy(&o.stderr).trim().to_owned(), None),
            Err(e) => (false, format!("Erro ao clicar: {e}"), None),
        }
    }
    #[cfg(not(windows))]
    {
        (
            false,
            format!("Clique nativo ({x},{y}) disponível no Windows."),
            None,
        )
    }
}

fn send_keys_native(text: &str, raw_shortcut: bool) -> (bool, String, Option<PathBuf>) {
    if text.is_empty() {
        return (false, "Texto/atalho vazio.".to_owned(), None);
    }
    #[cfg(windows)]
    {
        let payload = if raw_shortcut {
            text.to_owned()
        } else {
            escape_sendkeys(text)
        };
        let esc = payload.replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{esc}')"
        );
        match quiet_cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
        {
            Ok(o) if o.status.success() => (true, format!("Entrada enviada: {text}"), None),
            Ok(o) => (false, String::from_utf8_lossy(&o.stderr).trim().to_owned(), None),
            Err(e) => (false, format!("Erro SendKeys: {e}"), None),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = raw_shortcut;
        (
            false,
            "Envio de teclado nativo disponível no Windows.".to_owned(),
            None,
        )
    }
}

#[cfg(windows)]
fn escape_sendkeys(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '+' | '^' | '%' | '~' | '(' | ')' | '{' | '}' | '[' | ']' => {
                out.push('{');
                out.push(ch);
                out.push('}');
            }
            _ => out.push(ch),
        }
    }
    out
}

fn unix_now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}
