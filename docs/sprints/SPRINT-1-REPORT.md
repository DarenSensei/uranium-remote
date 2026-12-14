# Sprint 1 report: desktop foundation

- **Date:** 2026-12-14
- **Scope:** branded desktop shell and project foundation. No remote connectivity.
- **Test machine:** Windows 11 Home Single Language, build 26300, x64 (see `docs/ENVIRONMENT.md`).

Every result below comes from a command that was actually run on that machine.

| Task | Result | Evidence |
| --- | --- | --- |
| UR-S1-01 Verify environment | Done | `docs/ENVIRONMENT.md` |
| UR-S1-02 Repo and conventions | Done locally; GitHub remote pending | `CONTRIBUTING.md`, `.gitignore`, `.editorconfig` |
| UR-S1-03 ADRs | Done | `docs/adr/ADR-001` to `ADR-004` |
| UR-S1-04 Scaffold Tauri 2 + React + TS | Done | Tauri CLI 2.13.1, React 19.3.1, TypeScript 6.0.3, Vite 8.4.2; exact versions in `package.json` and lockfiles |
| UR-S1-05 Folder structure | Done | Matches ADR-004 |
| UR-S1-06 Capabilities and CSP | Done | Only 3 commands granted; strict CSP; release `index.html` has no inline script |
| UR-S1-07 Design tokens and components | Done | `docs/DESIGN_SYSTEM.md` |
| UR-S1-08 Layout and dashboard | Done | Sidebar navigation, dashboard, min window 1024 x 640 |
| UR-S1-09 Device list placeholder | Done | Empty state by default; sample rows only in dev with `VITE_SAMPLE_DEVICES=true`; text search of the release bundle found no sample data |
| UR-S1-10 Local settings | Done | `%APPDATA%\com.uraniumremote.desktop\settings.json`, schema v1, corrupt-file fallback |
| UR-S1-11 Logging | Done | Daily files, 7 kept, redaction helper |
| UR-S1-12 Installer smoke test | Partly done | Windows 11: silent per-user install (exit 0, no admin), app launched at Medium integrity and logged its start, uninstall removed program files and the uninstall entry. Windows 10 not tested (no test machine). Visual check of the installed app left to the Product Owner. |
| UR-S1-13 CI | Not started (optional) | Needs the GitHub remote |
| UR-S1-14 Documentation | Done | `README.md`, `docs/SETUP.md`, `docs/COMPATIBILITY.md` |

## Test results

| Check | Command | Result |
| --- | --- | --- |
| TypeScript | `npm run typecheck` | Passed, no errors |
| UI unit tests | `npm test` (Vitest 5.1.2) | 7 passed, 0 failed |
| Rust unit tests | `cargo test` | 12 passed, 0 failed |
| Release build | `npm run tauri build` | Passed; `Uranium Remote_0.1.0_x64-setup.exe`, 1.63 MiB |

## Known limitations and follow-ups

- Installer is unsigned, so SmartScreen warns on other PCs (decision D13).
- Uninstall keeps settings and logs in `%APPDATA%` / `%LOCALAPPDATA%` (standard NSIS behaviour). Decide whether uninstall should offer to delete them.
- The development PC's DNS intermittently failed to resolve `static.crates.io` and `github.com`; retries succeeded.
- Windows 10 22H2 compatibility untested.
