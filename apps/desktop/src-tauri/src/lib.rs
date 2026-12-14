//! Uranium Remote desktop app, Sprint 1 foundation.
//!
//! Sprint 1 scope: app shell, local settings and logging only. There is deliberately
//! no networking, screen capture, input injection or device identity here yet.

mod logging;
mod redact;
mod settings;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

struct AppState {
    settings: Mutex<settings::Settings>,
    settings_path: PathBuf,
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let guard = logging::init(&app.path().app_log_dir()?)?;
            app.manage(LogGuard(guard));

            let settings_path = app.path().app_config_dir()?.join(settings::FILE_NAME);
            let loaded = settings::load(&settings_path);
            if let Some(warning) = &loaded.warning {
                tracing::warn!(%warning, "using default settings");
            }
            app.manage(AppState { settings: Mutex::new(loaded.settings), settings_path });

            tracing::info!(version = %app.package_info().version, "Uranium Remote started");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info, get_settings, save_settings])
        .run(tauri::generate_context!())
        .expect("error while running Uranium Remote");
}
