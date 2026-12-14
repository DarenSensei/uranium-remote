# ADR-001: Technology stack for the desktop application

- **Date:** 2026-12-14
- **Status:** Accepted by the Product Owner (readiness review decision D2)

## Context

Uranium Remote is a Windows 10/11 remote-support app built on a ₱0 budget. The readiness review (Dec 2026) assessed the proposed stack for Windows support, maturity, packaging, security, licensing and setup cost.

## Decision

- Desktop shell: **Tauri 2** (MIT/Apache-2.0), using the WebView2 runtime that ships with Windows 10 1803+ and Windows 11.
- UI: **React + TypeScript**, built with **Vite**, styled with **Tailwind CSS**.
- Native code: **Rust** on the MSVC toolchain.
- Tests: **Vitest** for the UI, `cargo test` for Rust. End-to-end UI tests are added when the UI has behaviour worth automating.
- Package manager: **npm**, with `package-lock.json` committed and exact versions in `package.json`.
- **Deferred to Phase 5 (Internet):** Node.js backend, REST API, WebSocket signaling, PostgreSQL, Docker Compose, STUN/TURN.

## Consequences

- One installer per release (NSIS, per-user by default, no admin needed).
- Contributors need VS Build Tools (C++ workload), Rust and Node.js LTS.
- Backend technology is revisited before Phase 5; Rust (axum) remains an option.
