use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: String,
    pub ports: String,
    pub running: bool,
}

#[derive(Debug, Clone)]
pub struct DockerImage {
    pub repository: String,
    pub tag: String,
    pub id: String,
    pub size: String,
}

#[derive(Debug, Clone)]
pub struct LocalPortEntry {
    pub proto: String,
    pub address: String,
    pub port: u16,
    pub pid: u32,
    pub process_name: String,
}

fn quiet_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Lists local Docker containers on demand (never polls in background -> 0% idle CPU).
pub fn list_docker_containers() -> Result<Vec<DockerContainer>, String> {
    let out = quiet_cmd("docker")
        .args([
            "ps",
            "-a",
            "--format",
            "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}",
        ])
        .output()
        .map_err(|e| format!("Docker CLI não encontrado: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut list = Vec::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let status = parts[3].to_owned();
        let running = status.starts_with("Up ");
        list.push(DockerContainer {
            id: parts[0].to_owned(),
            name: parts[1].to_owned(),
            image: parts[2].to_owned(),
            status,
            ports: parts.get(4).copied().unwrap_or("").to_owned(),
            running,
        });
    }
    Ok(list)
}

/// Lists local Docker images on demand.
pub fn list_docker_images() -> Result<Vec<DockerImage>, String> {
    let out = quiet_cmd("docker")
        .args([
            "images",
            "--format",
            "{{.Repository}}\t{{.Tag}}\t{{.ID}}\t{{.Size}}",
        ])
        .output()
        .map_err(|e| format!("Docker CLI não encontrado: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(stdout
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split('\t').collect();
            if p.len() < 4 {
                return None;
            }
            Some(DockerImage {
                repository: p[0].to_owned(),
                tag: p[1].to_owned(),
                id: p[2].to_owned(),
                size: p[3].to_owned(),
            })
        })
        .collect())
}

/// Starts, stops, or restarts a Docker container by ID.
pub fn docker_container_action(id: &str, action: &str) -> Result<String, String> {
    if !matches!(action, "start" | "stop" | "restart" | "rm") {
        return Err(format!("Ação Docker inválida: {action}"));
    }
    let out = quiet_cmd("docker")
        .args([action, id])
        .output()
        .map_err(|e| format!("Erro ao executar docker {action}: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(format!("Container {id}: ação '{action}' concluída."))
}

/// Reads the last `tail` lines of logs from a Docker container.
pub fn docker_container_logs(id: &str, tail: usize) -> Result<String, String> {
    let out = quiet_cmd("docker")
        .args(["logs", "--tail", &tail.min(500).to_string(), id])
        .output()
        .map_err(|e| format!("Erro ao ler logs: {e}"))?;
    let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(&stderr);
    }
    Ok(combined)
}

/// Checks whether the workspace contains a `docker-compose.yml` or `compose.yaml`.
pub fn has_docker_compose(root: &Path) -> bool {
    [
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ]
    .iter()
    .any(|name| root.join(name).is_file())
}

/// Executes `docker compose up -d`, `down`, or `ps` inside the workspace root.
pub fn docker_compose_action(root: &Path, action: &str) -> Result<String, String> {
    let args: &[&str] = match action {
        "up" => &["compose", "up", "-d"],
        "down" => &["compose", "down"],
        "ps" => &["compose", "ps"],
        _ => return Err(format!("Ação Compose inválida: {action}")),
    };
    let out = quiet_cmd("docker")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|e| format!("Erro docker compose: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(stderr.trim().to_owned());
    }
    let msg = if stdout.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    Ok(if msg.is_empty() {
        format!("docker compose {action} concluído.")
    } else {
        msg.to_owned()
    })
}

/// Lists listening TCP local ports and their owning PID / process name (on demand).
pub fn list_local_ports() -> Result<Vec<LocalPortEntry>, String> {
    #[cfg(windows)]
    {
        list_local_ports_windows()
    }
    #[cfg(not(windows))]
    {
        list_local_ports_unix()
    }
}

#[cfg(windows)]
fn list_local_ports_windows() -> Result<Vec<LocalPortEntry>, String> {
    let mut pid_names: HashMap<u32, String> = HashMap::new();
    if let Ok(tl) = quiet_cmd("tasklist").args(["/FO", "CSV", "/NH"]).output() {
        for line in String::from_utf8_lossy(&tl.stdout).lines() {
            let cols: Vec<&str> = line.split("\",\"").collect();
            if cols.len() >= 2 {
                let name = cols[0].trim_matches('"').to_owned();
                if let Ok(pid) = cols[1].trim_matches('"').parse::<u32>() {
                    pid_names.insert(pid, name);
                }
            }
        }
    }

    let out = quiet_cmd("netstat")
        .args(["-ano", "-p", "TCP"])
        .output()
        .map_err(|e| format!("Falha ao executar netstat: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    for line in stdout.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 || !cols[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        let state = cols[3];
        if !state.eq_ignore_ascii_case("LISTENING") && !state.eq_ignore_ascii_case("OUVINDO") {
            continue;
        }
        let local = cols[1];
        let Some((addr, port_str)) = local.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        let Ok(pid) = cols[4].parse::<u32>() else {
            continue;
        };
        if pid == 0 {
            continue;
        }
        let process_name = pid_names
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| format!("PID {pid}"));
        entries.push(LocalPortEntry {
            proto: "TCP".to_owned(),
            address: addr.to_owned(),
            port,
            pid,
            process_name,
        });
    }
    entries.sort_by_key(|e| (e.port, e.pid));
    entries.dedup_by_key(|e| (e.port, e.pid));
    Ok(entries)
}

#[cfg(not(windows))]
fn list_local_ports_unix() -> Result<Vec<LocalPortEntry>, String> {
    let out = quiet_cmd("ss")
        .args(["-ltnp"])
        .output()
        .map_err(|e| format!("Falha ao executar ss: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    for line in stdout.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let Some((addr, port_str)) = cols[3].rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        let proc_col = cols.get(5).copied().unwrap_or("");
        let pid = proc_col
            .split("pid=")
            .nth(1)
            .and_then(|s| s.split(',').next())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let name = proc_col
            .split('"')
            .nth(1)
            .unwrap_or("process")
            .to_owned();
        entries.push(LocalPortEntry {
            proto: "TCP".to_owned(),
            address: addr.to_owned(),
            port,
            pid,
            process_name: name,
        });
    }
    entries.sort_by_key(|e| (e.port, e.pid));
    Ok(entries)
}

/// Terminates a local process by PID (used to free stuck dev ports like 3000/8080/5432).
pub fn kill_process_by_pid(pid: u32) -> Result<String, String> {
    if pid <= 4 {
        return Err("Recusado encerrar processo crítico do sistema.".to_owned());
    }
    #[cfg(windows)]
    let out = quiet_cmd("taskkill")
        .args(["/PID", &pid.to_string(), "/F"])
        .output()
        .map_err(|e| format!("Erro taskkill: {e}"))?;
    #[cfg(not(windows))]
    let out = quiet_cmd("kill")
        .args(["-9", &pid.to_string()])
        .output()
        .map_err(|e| format!("Erro kill: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(format!("Processo PID {pid} encerrado."))
}
