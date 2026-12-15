//! Local, non-secret application settings (task UR-S1-10).
//!
//! Settings live in a JSON file in the per-user app config folder
//! (`%APPDATA%\com.uraniumremote.desktop\settings.json`). This file must never hold
//! secrets: keys and the access-password hash live in DPAPI-protected files instead.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "settings.json";
pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Controller,
    Host,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Unknown fields are ignored and missing fields take their defaults, so older and
/// newer files of the same schema version still load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema_version: u32,
    pub device_display_name: String,
    pub role: Role,
    pub theme: Theme,
    /// Accept connections again when the app starts (set by the Hosting switch).
    pub hosting_enabled: bool,
    /// Let paired PCs show this PC's desktop background as a small thumbnail.
    pub share_wallpaper: bool,
    /// Be reachable over the Internet through the built-in free public servers (ADR-008).
    pub use_online_servers: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            device_display_name: String::new(),
            role: Role::default(),
            theme: Theme::default(),
            hosting_enabled: false,
            share_wallpaper: true,
            use_online_servers: true,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SettingsError {
    DisplayNameTooLong,
    DisplayNameHasControlChars,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DisplayNameTooLong => write!(
                f,
                "Device name must be {MAX_DISPLAY_NAME_CHARS} characters or fewer."
            ),
            Self::DisplayNameHasControlChars => {
                write!(f, "Device name cannot contain control characters.")
            }
        }
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    /// Trims and checks user-editable fields, and stamps the current schema version.
    pub fn validated(mut self) -> Result<Self, SettingsError> {
        self.device_display_name = self.device_display_name.trim().to_string();
        if self.device_display_name.chars().count() > MAX_DISPLAY_NAME_CHARS {
            return Err(SettingsError::DisplayNameTooLong);
        }
        if self.device_display_name.chars().any(char::is_control) {
            return Err(SettingsError::DisplayNameHasControlChars);
        }
        self.schema_version = SCHEMA_VERSION;
        Ok(self)
    }
}

/// Result of loading settings. `warning` explains why defaults were used, if they were.
#[derive(Debug)]
pub struct Loaded {
    pub settings: Settings,
    pub warning: Option<String>,
}

impl Loaded {
    fn defaults(warning: Option<String>) -> Self {
        Self { settings: Settings::default(), warning }
    }
}

/// Loads settings, falling back to defaults on any problem. Never panics.
/// A file that is not valid JSON is copied aside so the user's data is not lost.
pub fn load(path: &Path) -> Loaded {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::defaults(None),
        Err(e) => return Loaded::defaults(Some(format!("could not read settings file: {e}"))),
    };

    match serde_json::from_str::<Settings>(&text) {
        Ok(s) if s.schema_version > SCHEMA_VERSION => Loaded::defaults(Some(format!(
            "settings schema {} is newer than supported version {SCHEMA_VERSION}",
            s.schema_version
        ))),
        Ok(s) => match s.validated() {
            Ok(valid) => Loaded { settings: valid, warning: None },
            Err(e) => Loaded::defaults(Some(format!("invalid settings: {e}"))),
        },
        Err(e) => {
            let backup = corrupt_backup_path(path);
            let kept = fs::copy(path, &backup).is_ok();
            Loaded::defaults(Some(if kept {
                format!("settings file is not valid JSON ({e}); a copy was kept at {}", backup.display())
            } else {
                format!("settings file is not valid JSON ({e}); backup copy failed")
            }))
        }
    }
}

/// Writes settings to a temporary file, then renames it over the real file,
/// so a crash mid-write cannot leave a half-written settings file.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

fn corrupt_backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.corrupt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redact::is_sensitive_key;

    fn temp_settings_path() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join(FILE_NAME);
        (dir, path)
    }

    #[test]
    fn missing_file_gives_defaults_without_warning() {
        let (_dir, path) = temp_settings_path();
        let loaded = load(&path);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warning.is_none());
    }

    #[test]
    fn save_then_load_round_trips() {
        let (_dir, path) = temp_settings_path();
        let s = Settings {
            device_display_name: "Front desk PC".into(),
            role: Role::Host,
            theme: Theme::Dark,
            ..Settings::default()
        };
        save(&path, &s).expect("save");
        let loaded = load(&path);
        assert_eq!(loaded.settings, s);
        assert!(loaded.warning.is_none());
        assert!(!path.with_extension("json.tmp").exists(), "temp file must not remain");
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults_and_keeps_a_copy() {
        let (_dir, path) = temp_settings_path();
        fs::write(&path, "{ this is not json").expect("write");
        let loaded = load(&path);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warning.expect("warning").contains("not valid JSON"));
        assert!(corrupt_backup_path(&path).exists());
    }

    #[test]
    fn newer_schema_is_not_trusted() {
        let (_dir, path) = temp_settings_path();
        fs::write(&path, r#"{"schemaVersion": 99, "deviceDisplayName": "x"}"#).expect("write");
        let loaded = load(&path);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warning.is_some());
    }

    #[test]
    fn unknown_fields_are_ignored_and_missing_fields_default() {
        let (_dir, path) = temp_settings_path();
        fs::write(&path, r#"{"schemaVersion": 1, "role": "host", "futureThing": true}"#).expect("write");
        let loaded = load(&path);
        assert_eq!(loaded.settings.role, Role::Host);
        assert_eq!(loaded.settings.theme, Theme::System);
        assert!(loaded.warning.is_none());
    }

    #[test]
    fn display_name_is_trimmed() {
        let s = Settings { device_display_name: "  Lab PC  ".into(), ..Settings::default() };
        assert_eq!(s.validated().expect("valid").device_display_name, "Lab PC");
    }

    #[test]
    fn display_name_too_long_is_rejected() {
        let s = Settings { device_display_name: "a".repeat(MAX_DISPLAY_NAME_CHARS + 1), ..Settings::default() };
        assert_eq!(s.validated(), Err(SettingsError::DisplayNameTooLong));
    }

    #[test]
    fn display_name_with_control_chars_is_rejected() {
        let s = Settings { device_display_name: "bad\u{0007}name".into(), ..Settings::default() };
        assert_eq!(s.validated(), Err(SettingsError::DisplayNameHasControlChars));
    }

    #[test]
    fn settings_contain_no_secret_fields() {
        let value = serde_json::to_value(Settings::default()).expect("serialize");
        let object = value.as_object().expect("object");
        for key in object.keys() {
            assert!(!is_sensitive_key(key), "settings must not hold secrets, found field {key}");
        }
    }
}
