# Sprint 3 Plan: Attended remote viewing and control on the LAN

- **Status:** In progress (started 2026-12-14)
- **Inputs:** ADR-002 (media stack locked), ADR-005 (identity and pairing), PO decision 2026-12-14: Device ID connections LAN only for now.
- **Out of scope:** Internet connections, unattended access, file transfer, clipboard, multi-monitor choice (primary monitor only), audio, recording.

## User story

As a technician, I pick a paired PC on the Devices page and click **Connect**. The customer
sees "Technician PC wants to view and control this PC" and clicks **Allow** or **Deny**. If
allowed, I see their screen live and can use my mouse and keyboard on it. The customer sees
a banner the whole time and can end the session with one click.

## Session flow

1. Controller opens a trusted channel (Noise IK, ADR-005). Unknown or removed devices are refused.
2. Controller sends a session request: view only, or view and control.
3. Host shows the request **every time** (attended). No answer in 60 s = deny.
4. On Allow, the WebView2 viewer on the controller creates a WebRTC offer (receive video only).
   The offer and answer travel over the encrypted Noise channel. The host answers with str0m.
5. Host captures the primary monitor (DXGI, WGC fallback), encodes H.264 with Media Foundation,
   and sends it peer to peer. Keyframe on request (PLI) and every few seconds.
6. Controller input travels over the Noise channel as small messages with normalized
   coordinates. The host applies them with `SendInput` only while the session allows control.
7. Either side can end the session. On end, the host releases any held keys and buttons.

## Tasks

| # | Task | Files expected to change | Acceptance criteria |
| --- | --- | --- | --- |
| S3-1 | Session protocol and host approval prompt | `session.rs` (new), `lan.rs`, `audit.rs`, Session dialog | Request shown every time; Deny and timeout start nothing; audit records request, allow, deny, end |
| S3-2 | Host media pipeline in the app | `media/capture.rs`, `media/encode.rs` (from spikes P2/P3) | Primary monitor at up to 30 fps, about 4 Mbit/s cap; CPU recorded |
| S3-3 | WebRTC signalling over the Noise channel | `media/rtc.rs` (str0m), `session.rs` | WebView2 viewer connects on the LAN; ICE works with WebView2's hidden-IP candidates |
| S3-4 | Viewer page | `pages/ViewerPage.tsx` | Live video scaled to fit; quality line (fps, bitrate, round-trip); Disconnect |
| S3-5 | Remote input | `input.rs` (from spike P4), viewer handlers | Mouse move, buttons, wheel, keys and text; nothing applied in view-only sessions; keys released on end |
| S3-6 | Host session banner | Host UI | Always visible during a session: who, view or control, **End session**; ending works within 1 s |
| S3-7 | Stability | – | 10-minute session on loopback without freezes; PLI produces a keyframe |
| S3-8 | Docs | ADR-002 update, Sprint 3 report, SETUP | Match the code |

## Risks

- **WebView2 hides local IPs** behind `.local` mDNS names in ICE candidates; str0m may not resolve them. Fallbacks: rely on peer-reflexive candidates, or start WebView2 with local IPs shown (developer flag), decided by test.
- **Secure desktop:** UAC prompts, the lock screen and Ctrl+Alt+Del cannot be captured or controlled by a normal-privilege app. This is by design (project rules) and will show as a paused screen.
- **Input into elevated windows** (running as administrator) is blocked by Windows for a normal-privilege app. Documented, not bypassed.
- **Two-PC test** still needs a second PC; single-PC tests use two profiles.
- **Bandwidth:** about 0.5 to 4 Mbit/s depending on screen activity; fine for LAN.
