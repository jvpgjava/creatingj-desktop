use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const STUDIO_CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_UPDATE_MANIFEST_URL: &str = "https://creatingj.jgnx.com.br/downloads/latest.json";

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_notes: String,
    pub download_url: String,
    pub sha256: Option<String>,
}

/// Compares semantic versions (`major.minor.patch`, ignoring leading `v`).
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    fn parse(v: &str) -> (u64, u64, u64) {
        let clean = v
            .trim()
            .trim_start_matches('v')
            .split('-')
            .next()
            .unwrap_or("0.0.0");
        let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    }
    parse(latest) > parse(current)
}

/// Checks for a newer `CreatingJ Studio` release from either our `latest.json` manifest or GitHub Releases API.
pub fn check_for_updates(manifest_url: &str) -> Result<UpdateCheckResult, String> {
    let url = manifest_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") && !url.starts_with("http://localhost") {
        return Err("URL de atualização deve usar HTTPS.".to_owned());
    }
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    let resp = agent
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "CreatingJ-Studio-Updater")
        .call()
        .map_err(|e| format!("Falha ao consultar atualizações: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .with_config()
        .limit(512 * 1024)
        .read_to_vec()
        .map_err(|e| format!("Erro lendo manifesto de atualização: {e}"))?;
    if status >= 400 {
        return Err(format!("Servidor de atualização retornou HTTP {status}."));
    }
    let json: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Manifesto JSON inválido: {e}"))?;

    parse_update_manifest(&json, STUDIO_CURRENT_VERSION)
}

/// Parses either `CreatingJ` `latest.json` or a GitHub Releases API JSON payload.
pub fn parse_update_manifest(json: &Value, current_version: &str) -> Result<UpdateCheckResult, String> {
    // 1. CreatingJ latest.json format
    if let Some(ver) = json.get("version").and_then(Value::as_str) {
        let download_url = json
            .get("downloadUrl")
            .or_else(|| json.get("download_url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let release_notes = json
            .get("notes")
            .or_else(|| json.get("releaseNotes"))
            .and_then(Value::as_str)
            .unwrap_or("Melhorias de performance e novas ferramentas na IDE.")
            .to_owned();
        let sha256 = json
            .get("sha256")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return Ok(UpdateCheckResult {
            current_version: current_version.to_owned(),
            latest_version: ver.trim_start_matches('v').to_owned(),
            update_available: is_newer_version(current_version, ver),
            release_notes,
            download_url,
            sha256,
        });
    }

    // 2. GitHub Releases API format (`tag_name`, `body`, `assets`)
    if let Some(tag) = json.get("tag_name").and_then(Value::as_str) {
        let download_url = json
            .get("assets")
            .and_then(Value::as_array)
            .and_then(|assets| {
                assets.iter().find_map(|a| {
                    let name = a.get("name").and_then(Value::as_str)?;
                    if std::path::Path::new(name)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                    {
                        a.get("browser_download_url")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    } else {
                        None
                    }
                })
            })
            .or_else(|| {
                json.get("html_url")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let release_notes = json
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        return Ok(UpdateCheckResult {
            current_version: current_version.to_owned(),
            latest_version: tag.trim_start_matches('v').to_owned(),
            update_available: is_newer_version(current_version, tag),
            release_notes,
            download_url,
            sha256: None,
        });
    }

    Err("Manifesto não contém 'version' nem 'tag_name'.".to_owned())
}

/// Downloads the official `CreatingJ-Studio-Setup.exe`, verifies optional SHA-256, and launches it.
pub fn download_and_launch_update(
    download_url: &str,
    expected_sha256: Option<&str>,
) -> Result<PathBuf, String> {
    let url = download_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") && !url.starts_with("http://localhost") {
        return Err("Download do instalador exige URL HTTPS.".to_owned());
    }
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .build();
    let agent: ureq::Agent = config.into();
    let resp = agent
        .get(url)
        .header("User-Agent", "CreatingJ-Studio-Updater")
        .call()
        .map_err(|e| format!("Erro ao baixar instalador: {e}"))?;
    let bytes = resp
        .into_body()
        .with_config()
        .limit(80 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("Erro lendo bytes do instalador: {e}"))?;

    if let Some(expected) = expected_sha256 {
        let digest = Sha256::digest(&bytes);
        let mut actual = String::with_capacity(64);
        for b in digest {
            let _ = write!(actual, "{b:02x}");
        }
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err(format!(
                "SHA-256 inválido no instalador baixado! Esperado {expected}, obtido {actual}."
            ));
        }
    }

    let dest = std::env::temp_dir().join("CreatingJ-Studio-Setup-update.exe");
    fs::write(&dest, &bytes).map_err(|e| format!("Falha ao salvar instalador temporário: {e}"))?;

    let mut cmd = Command::new(&dest);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map_err(|e| format!("Instalador baixado em {}, mas falhou ao iniciar: {e}", dest.display()))?;
    Ok(dest)
}
