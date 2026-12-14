# ADR-002: Native Rust media and input path on the host

- **Date:** 2026-12-14
- **Status:** Accepted in direction (decision D3). Transport library choice is pending proof-of-concept P1.

## Context

A webview can only capture the screen through a browser picker, cannot inject keyboard or mouse input, and cannot run without a visible window, which unattended access will later need.

## Decision

- On the **host**, screen capture (Windows Graphics Capture or DXGI Desktop Duplication), H.264 encoding (Media Foundation), the WebRTC sender and `SendInput` all run in Rust.
- On the **controller**, video is received, decoded and displayed by the webview's built-in WebRTC stack, subject to P1.
- The webview reaches native code only through narrowly scoped Tauri commands.

## Options considered

1. WebRTC end to end, Rust on host, browser on controller (chosen direction).
2. QUIC over `quinn` for LAN, WebRTC later (fallback if P1 fails).
3. Google libwebrtc via bindings (rejected: heavy build and licensing review).

## Consequences

- Sprint 3 starts with spikes P1 to P4; this ADR is revised with their results.
- No capture, encoding or input code is written in Sprint 1.
