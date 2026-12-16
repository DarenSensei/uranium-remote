# ADR-009: Android app, Stage A (phone controls a Windows PC)

- **Date:** 2026-12-16
- **Status:** Accepted for the Sprint A0 spike (Product Owner chose "Yes, Stage A spike first", 2026-12-16).
  Stage B (sharing the phone's screen) is not approved.
- **Plan:** "Uranium Remote for Android: plan" (project document, 2026-12-16)
- **Related:** ADR-002 (media path), ADR-005 (identity and pairing), ADR-006 (access password), ADR-008 (online servers)

## Context

The Product Owner asked for an Android app in the same category as established mobile
remote-support apps. Mobile was out of initial scope, so this is a scope change. The plan
splits the work: Stage A, a phone that controls Windows PCs; Stage B, optional phone screen
sharing, which Android limits heavily (consent every session, Accessibility for input).

## Decision

1. **One codebase.** The Android app is the same Tauri 2 app built for Android, with the same
   Rust core and React UI. The phone speaks the existing protocol, so PCs need no changes.
2. **Controller only.** On Android the app never accepts connections: hosting is not started,
   `set_hosting(true)` is refused, and connections arriving through a connection server are
   closed. Host-only settings (access password, start at sign-in, wallpaper sharing, role) are hidden.
3. **Key storage.** `secure_store` uses an AES-256-GCM key in Android Keystore (hardware-backed
   where present) instead of DPAPI. The key never leaves Keystore. The purpose label is
   authenticated data, matching the DPAPI entropy rule. Reached through JNI with framework
   classes only (`src-tauri/src/android.rs`); no Kotlin code.
4. **LAN discovery.** The app holds a Wi-Fi multicast lock so mDNS replies reach it.
5. **Phone UI.** `isPhone` (`src/lib/platform.ts`) switches to a phone layout with bottom tabs.
   The viewer uses touch gestures (`src/lib/touch.ts`): Touchpad mode (default) and Direct touch,
   pinch to zoom, two-finger scroll, long-press and two-finger tap for right-click, double-tap and
   drag. A key bar adds Esc, Tab, arrows, Home/End, PgUp/PgDn, Del, F1 to F12 and sticky Ctrl, Alt, Shift.
6. **Separate identity.** `tauri.android.conf.json` sets the Android package to
   `com.uraniumremote.mobile`; the Windows identifier stays `com.uraniumremote.desktop` so existing
   PCs keep their data folder and keys.
7. **Minimum Android 10** (API 29).

## Security properties and limits

- The phone gets its own X25519 identity and Device ID; pairing and sessions are unchanged
  (Noise XX / IK, host approval or access password).
- Keystore limit: code running as this app on an unlocked phone can use the key, the same
  baseline as DPAPI. Requiring the phone's screen lock (plan decision M6) is not done yet.
- A lost phone is revoked by removing it on the PC's Devices page.
- Typing on the phone keyboard is sent as text; Ctrl/Alt plus a letter becomes a shortcut.
  Ctrl+Alt+Del and the Windows key are not sent (secure desktop is out of scope).

## Open items (Sprint A0 gate, needs real phones)

- Video at 720p or better from a real PC to two test phones (Android WebView H.264 decode).
- Pairing, revoke and reconnect over LAN; mDNS discovery with the multicast lock.
- Internet path through the built-in online servers over mobile data.
- Soft-keyboard behaviour with Gboard and Samsung Keyboard (composition handling).
- Signing: the spike APK is signed with a throwaway debug key. A real release key must be
  created by the owner and kept private before any customer install.
