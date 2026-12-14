# Uranium Remote desktop app

Tauri 2 app: React + TypeScript UI in `src/`, Rust core in `src-tauri/`.

| Command | What it does |
| --- | --- |
| `npm run tauri dev` | Run the app with hot reload |
| `npm run check` | Type-check, Vitest unit tests, `cargo test` |
| `npm run tauri build` | Build the per-user NSIS installer |

## Security notes

- The UI can call only the three commands granted in `src-tauri/capabilities/default.json`:
  `app_info`, `get_settings`, `save_settings`. `build.rs` declares them so nothing else is
  exposed by default.
- A strict Content Security Policy is set in `src-tauri/tauri.conf.json`: only bundled
  scripts and styles, no remote content, no inline scripts in release builds.
- Settings hold no secrets; a unit test fails if a field name looks like one.
- Logs pass structured values through `redact::redact_json`.

See `../../docs/SETUP.md` for setup and file locations.
