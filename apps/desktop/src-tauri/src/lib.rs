//! Uranium Remote desktop app.
//!
//! Sprint 1: app shell, local settings and logging.
//! Sprint 2: device identity protected with DPAPI, trusted devices, LAN hosting,
//! discovery and pairing ("pair once"). Screen capture and input control are not
//! wired into the app yet (Sprint 3).

// The phone build is a controller only (ADR-009), so host-side code is unused there.
#![cfg_attr(mobile, allow(dead_code))]

mod access;
#[cfg(target_os = "android")]
mod android;
mod audit;
#[cfg(windows)]
mod desktop;
mod identity;
mod input;
mod lan;
mod logging;
#[cfg(windows)]
mod media;
mod mqtt;
mod net;
mod pairing;
mod public;
mod redact;
#[cfg(windows)]
mod rtc;
mod secure_store;
mod session;
mod settings;
mod trust;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Emitter, Manager};

struct AppState {
    settings: Arc<Mutex<settings::Settings>>,
    settings_path: PathBuf,
    identity: Arc<identity::Identity>,
    trust: Arc<Mutex<trust::TrustStore>>,
    audit: Arc<audit::AuditLog>,
    lan: Arc<lan::Lan>,
    sessions: Arc<session::Sessions>,
    access: Arc<access::Access>,
    thumbs_dir: PathBuf,
    net: Arc<net::Net>,
    public: Arc<public::PublicNet>,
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
    let mut validated = new_settings.validated().map_err(|e| e.to_string())?;
    // The Hosting switch owns this field; a Settings form opened earlier must not undo it.
    {
        let current = state.settings.lock().expect("settings lock poisoned");
        validated.hosting_enabled = current.hosting_enabled;
        validated.use_online_servers = current.use_online_servers; // owned by set_online_servers
    }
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

#[tauri::command]
fn hosting_status(state: tauri::State<'_, AppState>) -> lan::HostingStatus {
    state.lan.status()
}

#[tauri::command]
fn set_hosting(enabled: bool, state: tauri::State<'_, AppState>) -> Result<lan::HostingStatus, String> {
    #[cfg(mobile)]
    if enabled {
        return Err("This phone can connect to PCs, but cannot accept connections yet.".into());
    }
    let status = if enabled { state.lan.start_hosting(hosting_port())? } else { state.lan.stop_hosting() };
    // Remember the choice so hosting resumes when the app starts again.
    let mut s = state.settings.lock().expect("settings lock poisoned");
    if s.hosting_enabled != enabled {
        s.hosting_enabled = enabled;
        if let Err(e) = settings::save(&state.settings_path, &s) {
            tracing::warn!(error = %e, "could not remember the hosting choice");
        }
    }
    Ok(status)
}

#[tauri::command]
fn get_autostart() -> bool {
    #[cfg(windows)]
    return desktop::autostart_enabled();
    #[cfg(not(windows))]
    false
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        desktop::set_autostart(enabled)?;
        tracing::info!(enabled, "start at sign-in changed");
        Ok(desktop::autostart_enabled())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("Only available on Windows.".into())
    }
}

#[tauri::command]
fn internet_status(state: tauri::State<'_, AppState>) -> net::NetStatus {
    state.net.status()
}

/// Saves the connection server link and access code. An empty link turns Internet
/// connections off. `code: None` keeps the current access code.
#[tauri::command]
fn set_internet(link: String, code: Option<String>, state: tauri::State<'_, AppState>) -> Result<net::NetStatus, String> {
    let mut code = code;
    let r = state.net.configure(&link, code.as_deref());
    if let Some(c) = code.as_mut() {
        zeroize::Zeroize::zeroize(c);
    }
    if r.is_ok() {
        tracing::info!(on = !link.trim().is_empty(), "internet settings changed");
    }
    r
}

#[tauri::command]
fn online_status(state: tauri::State<'_, AppState>) -> public::PublicStatus {
    state.public.status()
}

/// Turns the built-in free online servers on or off, and remembers the choice.
#[tauri::command]
fn set_online_servers(enabled: bool, state: tauri::State<'_, AppState>) -> public::PublicStatus {
    state.public.set_enabled(enabled);
    let mut s = state.settings.lock().expect("settings lock poisoned");
    if s.use_online_servers != enabled {
        s.use_online_servers = enabled;
        if let Err(e) = settings::save(&state.settings_path, &s) {
            tracing::warn!(error = %e, "could not remember the online servers choice");
        }
    }
    tracing::info!(enabled, "built-in online servers changed");
    state.public.status()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct IceConfig {
    servers: Vec<net::IceServer>,
    /// Developer builds only (`URANIUM_FORCE_RELAY=1`): send video only through TURN.
    relay_only: bool,
}

/// TURN credentials for the viewer (empty when no relay is set up).
#[tauri::command]
async fn ice_servers(state: tauri::State<'_, AppState>) -> Result<IceConfig, String> {
    let net = state.net.clone();
    let mut servers = tauri::async_runtime::spawn_blocking(move || net.ice_servers()).await.map_err(|e| e.to_string())?;
    // Free public STUN servers: let the viewer learn its public address so video can go
    // directly between PCs on different networks. They never see the video.
    servers.push(net::IceServer {
        urls: public::STUN_SERVERS.iter().map(|(h, p)| format!("stun:{h}:{p}")).collect(),
        username: String::new(),
        credential: String::new(),
    });
    let relay_only = cfg!(debug_assertions) && std::env::var("URANIUM_FORCE_RELAY").is_ok_and(|v| v == "1");
    Ok(IceConfig { servers, relay_only })
}

#[tauri::command]
fn access_password_status(state: tauri::State<'_, AppState>) -> bool {
    state.access.is_set()
}

/// Sets (or with `None`, removes) the access password for unattended sessions.
#[tauri::command]
async fn set_access_password(password: Option<String>, state: tauri::State<'_, AppState>) -> Result<bool, String> {
    let (access, audit) = (state.access.clone(), state.audit.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let mut password = password;
        let r = access.set(password.as_deref());
        if let Some(p) = password.as_mut() {
            zeroize::Zeroize::zeroize(p);
        }
        r.map_err(|e| {
            tracing::warn!(error = %e, "access password not changed");
            e
        })?;
        let none = audit::Peer { device_id: None, name: None, address: None };
        if access.is_set() {
            audit.record(audit::Event::AccessPasswordSet, none, None);
        } else {
            audit.record(audit::Event::AccessPasswordRemoved, none, None);
        }
        Ok(access.is_set())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A paired host's wallpaper thumbnail (JPEG bytes). With `refresh`, asks the host for a
/// new one and keeps it; otherwise returns the kept copy, if any.
#[tauri::command]
async fn device_thumbnail(device_id: String, refresh: bool, state: tauri::State<'_, AppState>) -> Result<Option<Vec<u8>>, String> {
    let digits = lan::normalize_device_id(&device_id).ok_or("Not a Device ID.")?;
    let path = state.thumbs_dir.join(format!("{digits}.jpg"));
    if !refresh {
        return Ok(std::fs::read(&path).ok());
    }
    let (lan, sessions) = (state.lan.clone(), state.sessions.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let ch = lan.connect_paired(&device_id)?;
        let thumb = sessions.controller_info(ch)?;
        match &thumb {
            Some(t) => {
                let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
                let _ = std::fs::write(&path, t);
            }
            None => {
                let _ = std::fs::remove_file(&path);
            }
        }
        Ok(thumb)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Developer builds only: `URANIUM_PORT` lets several test copies host on one PC.
fn hosting_port() -> u16 {
    if cfg!(debug_assertions)
        && let Some(p) = std::env::var("URANIUM_PORT").ok().and_then(|v| v.parse().ok())
    {
        return p;
    }
    lan::DEFAULT_PORT
}

#[tauri::command]
async fn discover_hosts(state: tauri::State<'_, AppState>) -> Result<Vec<lan::DiscoveredHost>, String> {
    let lan = state.lan.clone();
    tauri::async_runtime::spawn_blocking(move || lan.discover(Duration::from_secs(3)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pair_with_host(
    address: String,
    password: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<lan::PairResult, String> {
    let lan = state.lan.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut password = password;
        let r = lan.pair_with_target(&address, password.as_deref());
        if let Some(p) = password.as_mut() {
            zeroize::Zeroize::zeroize(p);
        }
        r
    })
        .await
        .map_err(|e| e.to_string())?
}

/// The person's answer to a pairing request (host) or code check (controller).
#[tauri::command]
fn answer_pairing(request_id: u64, approve: bool, state: tauri::State<'_, AppState>) -> bool {
    state.lan.pending.answer(request_id, approve)
}

#[tauri::command]
fn list_trusted(state: tauri::State<'_, AppState>) -> Vec<trust::TrustedDevice> {
    state.trust.lock().expect("trust lock").list().to_vec()
}

#[tauri::command]
fn remove_trusted(device_id: String, state: tauri::State<'_, AppState>, app: tauri::AppHandle) -> Result<(), String> {
    let removed = state.trust.lock().expect("trust lock").remove(&device_id).map_err(|e| {
        tracing::error!(error = %e, "could not remove trusted device");
        "The device could not be removed. Details are in the app log.".to_string()
    })?;
    if let Some(d) = removed {
        state.audit.record(
            audit::Event::DeviceRemoved,
            audit::Peer { device_id: Some(&d.device_id), name: Some(&d.name), address: None },
            None,
        );
        let _ = app.emit("trusted-changed", serde_json::Value::Null);
    }
    Ok(())
}

#[tauri::command]
async fn test_connection(device_id: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let lan = state.lan.clone();
    tauri::async_runtime::spawn_blocking(move || lan.test_connection(&device_id))
        .await
        .map_err(|e| e.to_string())?
}

/// Controller: asks a paired host for a session. Resolves when the person there decides.
#[tauri::command]
async fn start_session(
    device_id: String,
    control: bool,
    password: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<session::SessionInfo, String> {
    let (lan, sessions) = (state.lan.clone(), state.sessions.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let ch = lan.connect_paired(&device_id)?;
        sessions.controller_start(ch, control, password)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Controller: the viewer's WebRTC offer; returns the host's answer.
#[tauri::command]
async fn viewer_offer(session_id: u64, sdp: String, state: tauri::State<'_, AppState>) -> Result<String, String> {
    let sessions = state.sessions.clone();
    tauri::async_runtime::spawn_blocking(move || sessions.controller_offer(session_id, sdp))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn viewer_input(session_id: u64, events: Vec<input::InputEvent>, state: tauri::State<'_, AppState>) -> Result<(), String> {
    state.sessions.controller_input(session_id, events)
}

#[tauri::command]
fn end_session(session_id: u64, state: tauri::State<'_, AppState>) {
    state.sessions.end(session_id, "ended by user");
}

#[tauri::command]
fn session_status(state: tauri::State<'_, AppState>) -> Vec<session::SessionInfo> {
    state.sessions.list()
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

/// A PC reaching this device through a connection server. Phones do not accept
/// connections yet (ADR-009), so the stream is closed straight away there.
fn accept_incoming(lan: &lan::Lan, stream: std::net::TcpStream) {
    #[cfg(mobile)]
    {
        let _ = (lan, stream);
        tracing::info!("incoming connection closed: this phone does not accept connections");
    }
    #[cfg(not(mobile))]
    lan.handle_relayed(stream);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let log_dir = profile_dir(app.path().app_log_dir()?);
            let guard = logging::init(&log_dir)?;
            app.manage(LogGuard(guard));
            #[cfg(windows)]
            str0m::crypto::from_feature_flags().install_process_default();

            let config_dir = profile_dir(app.path().app_config_dir()?);
            let data_dir = profile_dir(app.path().app_local_data_dir()?);

            let settings_path = config_dir.join(settings::FILE_NAME);
            let loaded = settings::load(&settings_path);
            if let Some(warning) = &loaded.warning {
                tracing::warn!(%warning, "using default settings");
            }
            let settings = Arc::new(Mutex::new(loaded.settings));

            let id = identity::load_or_create(&data_dir.join(identity::FILE_NAME)).map_err(|e| {
                tracing::error!(error = %e, "device identity unavailable");
                e
            })?;
            if let Some(warning) = &id.warning {
                tracing::warn!(%warning, "device identity replaced");
            }
            tracing::info!(device_id = %id.identity.device_id(), created = id.created, "device identity ready");
            let identity = Arc::new(id.identity);

            let (store, warning) = trust::TrustStore::load(&data_dir.join(trust::FILE_NAME));
            if let Some(warning) = warning {
                tracing::warn!(%warning, "trusted devices reset");
            }
            let trust = Arc::new(Mutex::new(store));
            let audit = Arc::new(audit::AuditLog::new(&data_dir));

            let handle = app.handle().clone();
            let notify: lan::Notify = Arc::new(move |event, payload| {
                match handle.emit(event, payload.clone()) {
                    Ok(()) => tracing::debug!(event, "ui event sent"),
                    Err(e) => tracing::error!(error = %e, event, "could not send ui event"),
                }
                // Also on a hosted session that started without a prompt (access password), so
                // the person at this PC always sees the session banner.
                let hosted_start = event == "session-started" && payload.get("role").and_then(|r| r.as_str()) == Some("host");
                if event == "pairing-request" || event == "session-request" || hosted_start {
                    // A pairing request must be seen: bring the window forward. Done on
                    // its own thread so window calls can never hold up the protocol.
                    let h = handle.clone();
                    std::thread::spawn(move || {
                        if let Some(w) = h.get_webview_window("main") {
                            #[cfg(desktop)]
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    });
                }
            });
            let name_settings = settings.clone();
            let name: lan::NameFn = Arc::new(move || {
                trust::clean_name(&name_settings.lock().expect("settings lock").device_display_name)
            });
            let pending = Arc::new(lan::Pending::default());
            let access = Arc::new(access::Access::load(&data_dir));
            let share_settings = settings.clone();
            let share: session::ShareFn =
                Arc::new(move || share_settings.lock().expect("settings lock").share_wallpaper);
            let sessions = Arc::new(session::Sessions::new(
                trust.clone(),
                audit.clone(),
                notify.clone(),
                pending.clone(),
                access.clone(),
                share,
            ));
            let lan = Arc::new(lan::Lan::new(
                identity.clone(),
                trust.clone(),
                audit.clone(),
                notify,
                name,
                pending,
                sessions.clone(),
            ));

            // Always accept connections while the app runs, like other remote-support
            // tools. This is safe because every connection still needs pairing approval,
            // and every session needs Allow or the owner's access password. If the network
            // is not ready yet (for example right after sign-in), keep trying for a while.
            //
            // On Android the phone is a controller only (ADR-009, Stage A): it never accepts
            // connections, because it cannot share its screen yet.
            let hosting_lan = lan.clone();
            #[cfg(not(mobile))]
            std::thread::spawn(move || {
                for attempt in 0..60 {
                    match hosting_lan.start_hosting(hosting_port()) {
                        Ok(_) => {
                            tracing::info!(attempt, "accepting connections");
                            return;
                        }
                        Err(e) => {
                            if attempt == 0 {
                                tracing::warn!(error = %e, "could not accept connections yet; retrying");
                            }
                            std::thread::sleep(Duration::from_secs(5));
                        }
                    }
                }
                tracing::error!("gave up starting to accept connections");
            });
            let thumbs_dir = data_dir.join("thumbs");
            let net = net::Net::load(identity.clone(), &data_dir);
            #[cfg(mobile)]
            {
                drop(hosting_lan);
                #[cfg(target_os = "android")]
                android::acquire_multicast_lock();
            }
            let relayed_lan = lan.clone();
            net.set_incoming(Arc::new(move |stream| accept_incoming(&relayed_lan, stream)));
            lan.set_internet(net.clone());
            net.start();
            let public = public::PublicNet::new(&identity);
            let tunneled_lan = lan.clone();
            public.set_incoming(Arc::new(move |stream| accept_incoming(&tunneled_lan, stream)));
            lan.set_public(public.clone());
            if settings.lock().expect("settings lock").use_online_servers {
                public.set_enabled(true);
            }
            app.manage(AppState { settings, settings_path, identity, trust, audit, lan, sessions, access, thumbs_dir, net, public });

            // Started by Windows at sign-in: open minimised in the taskbar (never hidden).
            #[cfg(windows)]
            if std::env::args().any(|a| a == desktop::AUTOSTART_ARG)
                && let Some(w) = app.get_webview_window("main")
            {
                let _ = w.minimize();
            }

            tracing::info!(version = %app.package_info().version, "Uranium Remote started");
            Ok(())
        })
        .on_window_event(|window, event| {
            // While a session is on, Close only minimises the window so the session is not
            // cut off by accident. The window stays in the taskbar (never hidden), and the
            // session can still be ended from its own Disconnect button.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
                && let Some(state) = window.try_state::<AppState>()
                && !state.sessions.list().is_empty()
            {
                api.prevent_close();
                #[cfg(desktop)]
                let _ = window.minimize();
                tracing::info!("close pressed during a session; window minimised instead");
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_settings,
            save_settings,
            device_identity,
            hosting_status,
            set_hosting,
            discover_hosts,
            pair_with_host,
            answer_pairing,
            list_trusted,
            remove_trusted,
            test_connection,
            start_session,
            viewer_offer,
            viewer_input,
            end_session,
            session_status,
            get_autostart,
            set_autostart,
            access_password_status,
            set_access_password,
            device_thumbnail,
            internet_status,
            set_internet,
            ice_servers,
            online_status,
            set_online_servers
        ])
        .run(tauri::generate_context!())
        .expect("error while running Uranium Remote");
}
