# Sprint A0: Android spike report

- **Date:** 2026-12-16
- **Goal:** prove that the existing Tauri app, Rust core and protocol run on Android as a
  controller (ADR-009).

## Results in the build machine

| Check | Result | Evidence |
| --- | --- | --- |
| Rust core compiles for `aarch64-linux-android` | Passed | `npx tauri android build --target aarch64 --apk` |
| Release APK builds, arm64 | Passed, 10.3 MB | `app-universal-release-unsigned.apk`, signed with a debug key for testing |
| APK size gate (under 30 MB) | Passed | 10.3 MB |
| Package, min SDK, permissions | `com.uraniumremote.mobile`, API 29, Internet + network state + Wi-Fi multicast | `aapt2 dump badging` |
| Frontend type check | Passed | `npx tsc --noEmit` |
| Frontend unit tests | 24 of 24 passed (12 new for touch gestures and key bar) | `npx vitest run` |
| Phone layout renders at 412 px, no sideways scroll | Passed | Playwright, Pixel 7 profile, Dashboard, Devices, Settings |
| Emulator run | Not done | The build machine has no hardware virtualisation |
| Rust unit tests | Not run here | They need Windows (DPAPI, capture); no Rust code they cover changed except `secure_store`'s non-Windows branch |

## Not yet tested (needs the Product Owner's phones and PC)

1. Install the APK, set a device name, pair with a PC on the same Wi-Fi (6-digit code).
2. Connect with Allow, then with the access password. Video shows; touchpad and direct touch work.
3. Phone keyboard, Ctrl+C / Ctrl+V from the key bar, two-finger scroll, pinch zoom.
4. Remove the phone on the PC; the phone can no longer connect.
5. Turn off Wi-Fi and connect over mobile data through the built-in online servers.

Record the phone models, Android versions, frame rate shown in the PC's log, and any failures.
