# Proof-of-concept results: P1 to P4

- **Date:** 2026-12-14
- **Approval:** readiness-review decision D9 (spike sprint after Sprint 1)
- **Machine:** Windows 11 Home build 26300, Intel Core i3-14100 (4C/8T), 7.6 GB RAM,
  NVIDIA GeForce GT 730 (driver 30.0.14.7514), primary monitor 1920x1080 at 75 Hz plus a
  second monitor to its left (virtual desktop 3840x1080). Display scaling 100%.
- Spike code lives in `spikes/` (git-ignored, throwaway). Every number below was measured by
  running that code on this machine. Nothing here is an estimate unless it says so.

## Summary

| Spike | Question | Result |
| --- | --- | --- |
| P2 Capture | Can we capture 1080p at 30 fps or more cheaply? | **PASS** |
| P4 Input | Can authorized input land accurately, and be blocked when not granted? | **PASS** (100% scaling only) |
| P3 Encode | Can we encode 1080p H.264 fast enough without paid codecs? | **PASS** (software encoder); hardware encoder found but not timed |
| P1 WebRTC | Can Rust send live screen video to the Chromium engine WebView2 uses? | **PASS on one PC (loopback), 45 s**; 10-minute and two-PC LAN runs still to do |

## P2: screen capture (`windows-capture` 2.0.1, MIT)

Primary monitor 1920x1080. "Copy" is the time to bring each frame into CPU memory.
An animated window was shown on screen so every frame changed.

| API | Screen | Frames/s | Copy avg / p95 | Process CPU (share of machine) |
| --- | --- | --- | --- | --- |
| Windows Graphics Capture | Static | 1.2 | 4.7 / 5.6 ms | 0.4% |
| DXGI Desktop Duplication | Static | 1.2 | 7.4 / 9.9 ms | 0.3% |
| Windows Graphics Capture | Animated | 67.0 | 2.7 / 3.0 ms | 2.9% |
| DXGI Desktop Duplication | Animated | 83.8 | 3.8 / 5.6 ms | 4.5% |

Both APIs only deliver frames when the screen changes, which keeps idle cost near zero.
Pass criterion (30 fps or more at 1080p) met by both. Not verified: whether the yellow WGC
capture border was suppressed (it was requested off), hybrid-GPU laptops, Windows 10.

## P4: authorized input (`SendInput`)

| Test | Result |
| --- | --- |
| Permission gate off: move request | Refused with `NotPermitted`; cursor did not move |
| Mouse accuracy: 36 points across both monitors, including edges | Max error **0 px** |
| Permission gate off: typing | Refused with `NotPermitted` |
| Typing `Uranium-123 ñé ✓` with Unicode key events into the test window | Received exactly (code points checked) |
| Safety check: test window not focused | Typing refused (`WrongWindow`); nothing sent to other apps |

Not verified: 125% and 150% display scaling (we did not change the user's settings), and
input to elevated (administrator) windows, which Windows blocks by design (UIPI).

## P3: H.264 encoding at 1920x1080, 4 Mbit/s target

| Encoder | Throughput | Encode avg / p95 per frame | Colour conversion (CPU) | Licensing |
| --- | --- | --- | --- | --- |
| Windows built-in "H264 Encoder MFT" (software) | 109.5 fps | 3.3 / 4.4 ms | 3.1 ms BGRA to NV12 | Ships with Windows |
| OpenH264 0.9.10 built from source (comparison only) | 15.6 fps | 48.3 / 70.1 ms | 14.0 ms | BSD source, but no Cisco patent coverage when self-built |

Hardware encoders Media Foundation reported: **"NVIDIA H.264 Encoder MFT"** (1). It was not
timed; it needs the asynchronous MFT path with a Direct3D device. Synthetic desktop-like frames
were used. Pass criterion (median under 16 ms) met by the Windows software encoder alone.

## P1: Rust WebRTC to Chromium

Pipeline: DXGI capture → BGRA to NV12 → Windows H.264 encoder (Baseline) → **str0m 0.26**
(sans-IO Rust WebRTC, MIT/Apache-2.0, Windows CNG crypto via the `wincrypto` feature) →
Microsoft Edge `RTCPeerConnection` on the same PC. Edge stands in for WebView2: same Chromium
engine, not the Tauri window itself.

Final run (45 s, animated screen, RTP timestamps from real capture time):

| Measure | Value |
| --- | --- |
| ICE + DTLS connected after offer | 33 ms |
| First decoded frame after page start | 2.06 s |
| Resolution received | 1920x1080 |
| Frames decoded / dropped / freezes | 1,023 / 0 / 0 |
| Frame rate at end of run | 25 fps |
| Packets lost | 0 of 8,962 |
| Browser jitter buffer | 10 ms |
| Browser decode time | 0.5 ms per frame |
| Host capture + convert + encode | 7.5 to 8.0 ms per frame |
| Average bitrate sent | about 430 kbit/s |
| Codec negotiated | H264, packetization-mode=1, profile-level-id=42001f |

**Bug found and fixed in the spike:** the first runs stamped RTP time as `frame index / 30`,
but screen frames arrive irregularly. The browser's jitter buffer grew to 355 ms and it
showed freezes and keyframe requests. Stamping RTP time from the real capture time fixed it
(jitter buffer 10 ms, no freezes). The product must do the same.

Not yet verified: a 10-minute run, two PCs over the LAN, the Tauri/WebView2 window itself,
responding to keyframe requests (PLI) by forcing an IDR frame, glass-to-glass latency, and
TURN (str0m leaves TURN to the application; this is a Phase 5 risk).

## Decisions these results support

1. **Transport:** str0m with `wincrypto` for the host. webrtc-rs was not tested.
2. **Capture:** DXGI Desktop Duplication for whole-monitor capture, Windows Graphics Capture
   as the fallback and for window capture.
3. **Encoding:** Windows built-in H.264 encoder first; try the hardware encoder when present;
   move the BGRA to NV12 conversion to the GPU later if CPU becomes a constraint.
4. **Controller:** decode and display in the webview's built-in WebRTC.

See ADR-002 for the updated decision.
