# Uranium Remote

Private Windows 10/11 remote desktop and remote-support application for the owner's
authorized computers and customers.

**Status: Sprint 1 (desktop foundation).** The app opens to a branded dashboard with a
device list, session history and settings. It has **no remote-connection features yet**:
no networking, screen capture or input control. Those arrive in later, separately
approved sprints.

## Principles

- Attended sessions always show a visible approve/reject prompt on the host.
- Unattended access (later) must be enabled by the device owner and is revocable.
- No stealth access, no security bypass, no recording by default.
- Secrets are never stored in plaintext.

## Repository layout

```text
apps/desktop/        Tauri 2 desktop app (React + TypeScript UI, Rust core)
crates/              Shared Rust crates (from Sprint 2)
docs/adr/            Architecture decision records
docs/planning/       Approved planning documents (charter, SRS, architecture, ...)
docs/SETUP.md        Developer setup, run, test and build
docs/DESIGN_SYSTEM.md
docs/COMPATIBILITY.md
docs/ENVIRONMENT.md  Recorded development environment
```

## Quick start

```powershell
cd apps\desktop
npm ci
npm run tauri dev
```

See [docs/SETUP.md](docs/SETUP.md) for prerequisites, tests and the installer build.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). The Product Owner approves scope, architecture and releases.
