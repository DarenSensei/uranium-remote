# ADR-002: Native Rust media and input path on the host

- **Date:** 2026-12-14 (updated the same day with spike results)
- **Status:** Accepted in direction (decision D3). Library choices **proposed** from spikes
  P1 to P4; awaiting Product Owner confirmation.

## Context

A webview can only capture the screen through a browser picker, cannot inject keyboard or mouse input, and cannot run without a visible window, which unattended access will later need.

## Decision

- On the **host**, screen capture, H.264 encoding, the WebRTC sender and `SendInput` all run in Rust.
- On the **controller**, video is received, decoded and displayed by the webview's built-in WebRTC stack.
- The webview reaches native code only through narrowly scoped Tauri commands.

### Proposed components (from `docs/spikes/SPIKE-RESULTS-P1-P4.md`)

| Concern | Choice | License | Evidence |
| --- | --- | --- | --- |
| Capture | `windows-capture` crate: DXGI Desktop Duplication first, Windows Graphics Capture fallback | MIT | P2: 84 / 67 fps at 1080p, under 5% CPU |
| Encoding | Windows built-in H.264 encoder (Media Foundation), Baseline profile; hardware MFT when present | OS component | P3: 3.3 ms per 1080p frame |
| WebRTC (host) | `str0m` 0.26 with `wincrypto` (Windows CNG) | MIT / Apache-2.0 | P1: 1080p to Chromium, 0 loss, 0 freezes, 10 ms jitter buffer |
| Input | `SendInput` through a permission gate that refuses when control is not granted | OS API | P4: 0 px error, gate verified |

### Rules learned from the spikes

- RTP timestamps must come from real capture time, not a fixed frame counter.
- Typing is only injected when the session's control permission is granted; the gate is the
  single path to `SendInput`.

## Options considered

1. WebRTC end to end: Rust (str0m) on host, browser on controller (chosen).
2. QUIC over `quinn` for LAN, WebRTC later (not needed: option 1 passed).
3. Google libwebrtc via bindings (rejected: heavy build and licensing review).
4. webrtc-rs 0.20 (not tested; str0m passed first).

## Open items

- 10-minute and two-PC LAN runs, and the Tauri window as the receiver.
- Keyframe-request handling, hardware encoder timing, 125%/150% scaling, Windows 10.
- TURN: str0m has no built-in TURN client; Phase 5 must supply relay sockets.
