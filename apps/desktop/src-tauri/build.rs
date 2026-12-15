fn main() {
    // Declaring the app's commands here means each one must be granted explicitly
    // in capabilities/default.json. Nothing is callable from the UI by default.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "app_info",
            "get_settings",
            "save_settings",
            "device_identity",
            "hosting_status",
            "set_hosting",
            "discover_hosts",
            "pair_with_host",
            "answer_pairing",
            "list_trusted",
            "remove_trusted",
            "test_connection",
            "start_session",
            "viewer_offer",
            "viewer_input",
            "end_session",
            "session_status",
            "get_autostart",
            "set_autostart",
            "access_password_status",
            "set_access_password",
            "device_thumbnail",
            "internet_status",
            "set_internet",
            "ice_servers",
            "online_status",
            "set_online_servers",
        ])),
    )
    .expect("failed to run tauri build script");
}
