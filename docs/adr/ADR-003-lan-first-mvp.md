# ADR-003: LAN-first MVP without a backend

- **Date:** 2026-12-14
- **Status:** Accepted by the Product Owner (decision D4)

## Context

The initial budget is ₱0 and development is local only. A backend that customers' PCs can reach requires hosting.

## Decision

- The MVP connects devices **directly on the LAN**. Devices pair with each other using device key pairs; there is no account server.
- Each device keeps its own session history and audit log locally (SQLite, added when sessions exist).
- The backend, signaling server, database and TURN relay arrive in **Phase 5** for Internet sessions.
- **No Windows service** in the attended MVP; the app runs as the signed-in user without elevation.
- One app with **controller** and **host** roles, not two separate apps.

## Consequences

- The API and database designs in `docs/planning/` apply from Phase 5; LAN pairing needs its own protocol design in Sprint 2.
- Session approval happens on the host device itself, which keeps consent local and visible.
