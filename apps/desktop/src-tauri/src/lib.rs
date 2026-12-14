//! Uranium Remote desktop app.
//!
//! Sprint 1: app shell, local settings and logging.
//! Sprint 2 (in progress): device identity protected with DPAPI, trusted devices and
//! LAN pairing. Screen capture and input control are not wired into the app yet.

mod identity;
mod logging;
mod pairing;
mod redact;
mod secure_store;
mod settings;
mod trust;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

struct AppState {
    settings: Mutex<settings::Settings>,
    settings_path: PathBuf,
    identity: identity::Identity,
}

/// Held for the app's lifetime so buffered log lines are flushed on exit.
struct LogGuard(#[allow(dead_code)] tracing_appender::non_blocking::WorkerGuard);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    name: &'static str,
    version: String,
}

#[tauri::command]
fn app_info(app: tauri::AppHandle) -> AppInfo {
    AppInfo { name: "Uranium Remote", version: app.package_info().version.to_string() }
}

#[tauri::command]
fn get_settings(state: tauri::State<'_, AppState>) -> settings::Settings {
    state.settings.lock().expect("settings lock poisoned").clone()
}

#[tauri::command]
fn save_settings(
    new_settings: settings::Settings,
    state: tauri::State<'_, AppState>,
) -> Result<settings::Settings, String> {
    let validated = new_settings.validated().map_err(|e| e.to_string())?;
    settings::save(&state.settings_path, &validated).map_err(|e| {
        tracing::error!(error = %e, "failed to save settings");
        "Settings could not be saved. Details are in the app log.".to_string()
    })?;
    *state.settings.lock().expect("settings lock poisoned") = validated.clone();
    if let Ok(value) = serde_json::to_value(&validated) {
        tracing::debug!(settings = %redact::redact_json(&value), "settings saved");
    }
    tracing::info!("settings saved");
    Ok(validated)
}

/// Returns only the public, human-readable identity. Keys never leave the Rust side.
#[tauri::command]
fn device_identity(state: tauri::State<'_, AppState>) -> identity::PublicIdentity {
    state.identity.public_info()
}

/// Developer builds only: `URANIUM_PROFILE=<name>` keeps a separate data folder so two
/// copies of the app can pair with each other on one PC. Release builds ignore it.
fn profile_dir(base: PathBuf) -> PathBuf {
    if !cfg!(debug_assertions) {
        return base;
    }
    match std::env::var("URANIUM_PROFILE") {
        Ok(name)
            if !name.is_empty()
                && name.len() <= 32
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
        {
            base.join("profiles").join(name)
        }
        _ => base,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let log_dir = profile_dir(app.path().app_log_dir()?);
            let guard = logging::init(&log_dir)?;
            app.manage(LogGuard(guard));

            let config_dir = profile_dir(app.path().app_config_dir()?);
            let data_dir = profile_dir(app.path().app_local_data_dir()?);

            let settings_path = config_dir.join(settings::FILE_NAME);
            let loaded = settings::load(&settings_path);
            if let Some(warning) = &loaded.warning {
                tracing::warn!(%warning, "using default settings");
            }

            let id = identity::load_or_create(&data_dir.join(identity::FILE_NAME)).map_err(|e| {
                tracing::error!(error = %e, "device identity unavailable");
                e
            })?;
            if let Some(warning) = &id.warning {
                tracing::warn!(%warning, "device identity replaced");
            }
            tracing::info!(device_id = %id.identity.device_id(), created = id.created, "device identity ready");

            app.manage(AppState {
                settings: Mutex::new(loaded.settings),
                settings_path,
                identity: id.identity,
            });

            tracing::info!(version = %app.package_info().version, "Uranium Remote started");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info, get_settings, save_settings, device_identity])
        .run(tauri::generate_context!())
        .expect("error while running Uranium Remote");
}
