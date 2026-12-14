# ADR-004: Repository structure

- **Date:** 2026-12-14
- **Status:** Accepted by the Product Owner (decision D5)

## Decision

Start small and add folders when a phase needs them.

```text
uranium-remote/
├── apps/
│   └── desktop/            Tauri 2 app
│       ├── src/            React + TypeScript UI
│       │   ├── components/ Reusable UI building blocks
│       │   ├── layout/     App shell (sidebar, header)
│       │   ├── pages/      One file per screen
│       │   ├── lib/        Typed wrappers around Tauri commands, helpers
│       │   └── styles/     Design tokens and global CSS
│       └── src-tauri/      Rust side of the app
│           ├── src/        settings, logging, commands
│           └── capabilities/
├── crates/                 Shared Rust crates (empty until Sprint 2)
├── docs/
│   ├── adr/                Architecture decision records
│   └── planning/           Approved planning documents
└── spikes/                 Proof-of-concept code, git-ignored
```

`backend/` and `infrastructure/` are added in Phase 5.
