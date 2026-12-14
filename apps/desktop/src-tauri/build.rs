fn main() {
    // Declaring the app's commands here means each one must be granted explicitly
    // in capabilities/default.json. Nothing is callable from the UI by default.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&["app_info", "get_settings", "save_settings", "device_identity"]),
        ),
    )
    .expect("failed to run tauri build script");
}
