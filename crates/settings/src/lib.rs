use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("URL inválida ou transporte HTTP remoto não permitido: {0}")]
    InvalidUrl(String),
    #[error("Erro de I/O ao acessar configurações: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao serializar/desserializar configurações: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeKind {
    #[default]
    Dark,
    Midnight,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceLayoutMode {
    #[default]
    Editor,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub bg_app: Rgb,
    pub bg_panel: Rgb,
    pub bg_editor: Rgb,
    pub bg_elevated: Rgb,
    pub border: Rgb,
    pub text_primary: Rgb,
    pub text_muted: Rgb,
    pub accent: Rgb,
    pub accent_secondary: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub danger: Rgb,
}

impl ThemeKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Dark => "CreatingJ Obsidian",
            Self::Midnight => "CreatingJ Midnight",
            Self::Light => "CreatingJ Daylight",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Dark => "Obsidian",
            Self::Midnight => "Midnight",
            Self::Light => "Daylight",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::Light)
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            // CreatingJ Obsidian — Zed × Cursor × Linear precision neutral dark
            Self::Dark => ThemePalette {
                bg_app: Rgb(13, 14, 18),
                bg_panel: Rgb(17, 19, 24),
                bg_editor: Rgb(20, 22, 27),
                bg_elevated: Rgb(27, 30, 38),
                border: Rgb(36, 40, 50),
                text_primary: Rgb(232, 235, 242),
                text_muted: Rgb(134, 141, 158),
                accent: Rgb(99, 140, 255),
                accent_secondary: Rgb(232, 179, 98),
                success: Rgb(58, 196, 138),
                warning: Rgb(235, 184, 78),
                danger: Rgb(240, 108, 118),
            },
            // CreatingJ Midnight — Deep Tokyo Night / Vercel obsidian
            Self::Midnight => ThemePalette {
                bg_app: Rgb(9, 10, 14),
                bg_panel: Rgb(13, 15, 21),
                bg_editor: Rgb(16, 18, 26),
                bg_elevated: Rgb(24, 28, 40),
                border: Rgb(34, 40, 56),
                text_primary: Rgb(230, 235, 246),
                text_muted: Rgb(124, 134, 160),
                accent: Rgb(122, 162, 247),
                accent_secondary: Rgb(115, 218, 202),
                success: Rgb(86, 208, 170),
                warning: Rgb(224, 175, 104),
                danger: Rgb(247, 118, 142),
            },
            // CreatingJ Daylight — Crisp Porcelain / Linear Light
            Self::Light => ThemePalette {
                bg_app: Rgb(242, 243, 246),
                bg_panel: Rgb(247, 248, 250),
                bg_editor: Rgb(255, 255, 255),
                bg_elevated: Rgb(236, 238, 244),
                border: Rgb(222, 226, 234),
                text_primary: Rgb(18, 20, 26),
                text_muted: Rgb(106, 112, 128),
                accent: Rgb(37, 99, 235),
                accent_secondary: Rgb(217, 119, 6),
                success: Rgb(21, 128, 61),
                warning: Rgb(180, 83, 9),
                danger: Rgb(220, 38, 38),
            },
        }
    }

    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Midnight,
            Self::Midnight => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[allow(clippy::unnecessary_wraps)]
fn default_wrap_guide() -> Option<usize> {
    Some(100)
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct EditorSettings {
    pub font_size: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub show_line_numbers: bool,
    pub low_power_reactive: bool,
    #[serde(default = "default_wrap_guide")]
    pub wrap_guide_column: Option<usize>,
    #[serde(default = "default_true")]
    pub show_minimap: bool,
    #[serde(default = "default_true")]
    pub show_inline_blame: bool,
    #[serde(default = "default_true")]
    pub sticky_scroll: bool,
    #[serde(default = "default_true")]
    pub auto_close_pairs: bool,
    #[serde(default)]
    pub format_on_save: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 13.5,
            tab_size: 4,
            insert_spaces: true,
            show_line_numbers: true,
            low_power_reactive: true,
            wrap_guide_column: default_wrap_guide(),
            show_minimap: true,
            show_inline_blame: true,
            sticky_scroll: true,
            auto_close_pairs: true,
            format_on_save: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformSettings {
    pub api_base_url: String,
    pub web_app_url: String,
    pub max_context_bytes: usize,
}

impl Default for PlatformSettings {
    fn default() -> Self {
        Self {
            api_base_url: "http://127.0.0.1:8080".to_owned(),
            web_app_url: "http://localhost:4200".to_owned(),
            max_context_bytes: 65_536,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StudioSettings {
    pub theme: ThemeKind,
    pub editor: EditorSettings,
    pub platform: PlatformSettings,
    pub show_sidebar: bool,
    pub show_ai_panel: bool,
    pub show_bottom_panel: bool,
    #[serde(default)]
    pub layout_mode: WorkspaceLayoutMode,
    #[serde(default)]
    pub recent_workspaces: Vec<String>,
    #[serde(default)]
    pub evidence_output_dir: String,
}

impl StudioSettings {
    pub fn default_workspace_layout() -> Self {
        Self {
            theme: ThemeKind::Dark,
            editor: EditorSettings::default(),
            platform: PlatformSettings::default(),
            show_sidebar: true,
            show_ai_panel: true,
            show_bottom_panel: false,
            layout_mode: WorkspaceLayoutMode::Editor,
            recent_workspaces: Vec::new(),
            evidence_output_dir: String::new(),
        }
    }

    pub fn resolved_evidence_dir(&self, workspace_root: Option<&Path>) -> PathBuf {
        let custom = self.evidence_output_dir.trim();
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
        if let Some(root) = workspace_root {
            return root.join(".creatingj").join("evidencias");
        }
        if let Ok(home) = env::var("USERPROFILE").or_else(|_| env::var("HOME")) {
            return PathBuf::from(home)
                .join("Documents")
                .join("CreatingJ-Evidencias");
        }
        env::temp_dir().join("creatingj-evidencias")
    }

    pub fn push_recent_workspace(&mut self, path: &Path) {
        let s = path.display().to_string();
        self.recent_workspaces.retain(|p| p != &s);
        self.recent_workspaces.insert(0, s);
        self.recent_workspaces.truncate(8);
    }

    pub fn validate(&self) -> Result<(), SettingsError> {
        validate_transport_url(&self.platform.api_base_url)?;
        validate_transport_url(&self.platform.web_app_url)?;
        Ok(())
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), SettingsError> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(self)?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, payload)?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    pub fn load_or_default(path: &Path) -> Result<Self, SettingsError> {
        if !path.exists() {
            return Ok(Self::default_workspace_layout());
        }
        let raw = fs::read_to_string(path)?;
        let parsed: Self = serde_json::from_str(&raw)?;
        parsed.validate()?;
        Ok(parsed)
    }
}

pub fn default_settings_path() -> Option<PathBuf> {
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?;
    Some(
        PathBuf::from(home)
            .join(".creatingj")
            .join("studio-settings.json"),
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OpenFileSession {
    pub path: String,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StudioSession {
    pub last_workspace: Option<String>,
    #[serde(default)]
    pub open_files: Vec<OpenFileSession>,
    pub active_tab: Option<usize>,
}

impl StudioSession {
    pub fn load_default() -> Self {
        let Some(path) = default_session_path() else {
            return Self::default();
        };
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_default(&self) -> Result<(), SettingsError> {
        let Some(path) = default_session_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, payload)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

pub fn default_session_path() -> Option<PathBuf> {
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?;
    Some(
        PathBuf::from(home)
            .join(".creatingj")
            .join("studio-session.json"),
    )
}

pub fn validate_transport_url(raw: &str) -> Result<String, SettingsError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.starts_with("https://") && trimmed.len() > "https://".len() {
        return Ok(trimmed.to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host_port = rest.split('/').next().unwrap_or("");
        let host = if let Some(v6) = host_port.strip_prefix('[') {
            v6.split(']').next().unwrap_or("")
        } else {
            host_port.split(':').next().unwrap_or("")
        };
        if matches!(
            host.to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "::1"
        ) {
            return Ok(trimmed.to_owned());
        }
    }
    Err(SettingsError::InvalidUrl(raw.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_remote_http_and_accepts_https_or_loopback() {
        assert!(validate_transport_url("https://api.creatingj.dev/").is_ok());
        assert!(validate_transport_url("http://127.0.0.1:8080").is_ok());
        assert!(validate_transport_url("http://localhost:4200").is_ok());
        assert!(validate_transport_url("http://[::1]:8080").is_ok());
        assert!(validate_transport_url("http://api.creatingj.dev").is_err());
        assert!(validate_transport_url("ftp://example.com").is_err());
    }

    #[test]
    fn atomic_save_and_reload_preserves_settings_without_secrets() {
        let dir = std::env::temp_dir().join(format!("creatingj-settings-{}", std::process::id()));
        let file = dir.join("studio.json");
        let mut settings = StudioSettings::default_workspace_layout();
        settings.theme = ThemeKind::Midnight;
        settings.save_atomic(&file).expect("save should succeed");

        let raw = fs::read_to_string(&file).expect("read should succeed");
        assert!(!raw.to_ascii_lowercase().contains("api_key"));
        assert!(!raw.to_ascii_lowercase().contains("secret"));

        let loaded = StudioSettings::load_or_default(&file).expect("reload should succeed");
        assert_eq!(settings, loaded);
        let _ = fs::remove_dir_all(&dir);
    }
}
