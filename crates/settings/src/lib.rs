use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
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
    Light,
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
    pub success: Rgb,
    pub warning: Rgb,
    pub danger: Rgb,
}

impl ThemeKind {
    pub fn palette(self) -> ThemePalette {
        match self {
            Self::Dark => ThemePalette {
                bg_app: Rgb(25, 27, 32),
                bg_panel: Rgb(30, 33, 39),
                bg_editor: Rgb(35, 39, 46),
                bg_elevated: Rgb(42, 47, 58),
                border: Rgb(48, 54, 67),
                text_primary: Rgb(220, 224, 232),
                text_muted: Rgb(134, 144, 162),
                accent: Rgb(97, 175, 239),
                success: Rgb(152, 195, 121),
                warning: Rgb(229, 192, 123),
                danger: Rgb(224, 108, 117),
            },
            Self::Light => ThemePalette {
                bg_app: Rgb(241, 243, 246),
                bg_panel: Rgb(246, 248, 250),
                bg_editor: Rgb(255, 255, 255),
                bg_elevated: Rgb(232, 236, 242),
                border: Rgb(220, 225, 233),
                text_primary: Rgb(24, 29, 38),
                text_muted: Rgb(96, 108, 128),
                accent: Rgb(37, 99, 235),
                success: Rgb(22, 163, 74),
                warning: Rgb(180, 83, 9),
                danger: Rgb(220, 38, 38),
            },
        }
    }

    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    pub font_size: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub show_line_numbers: bool,
    pub low_power_reactive: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 13.5,
            tab_size: 4,
            insert_spaces: true,
            show_line_numbers: true,
            low_power_reactive: true,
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
        }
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
        settings.theme = ThemeKind::Light;
        settings.save_atomic(&file).expect("save should succeed");

        let raw = fs::read_to_string(&file).expect("read should succeed");
        assert!(!raw.to_ascii_lowercase().contains("api_key"));
        assert!(!raw.to_ascii_lowercase().contains("secret"));

        let loaded = StudioSettings::load_or_default(&file).expect("reload should succeed");
        assert_eq!(settings, loaded);
        let _ = fs::remove_dir_all(&dir);
    }
}
