# Developer setup (Windows 10/11)

## 1. Install the tools (one time)

| Tool | Required | How |
| --- | --- | --- |
| Microsoft C++ Build Tools, "Desktop development with C++" | Yes | Visual Studio Installer |
| WebView2 Runtime | Yes | Built into Windows 10 1803+ and Windows 11 |
| Rust (rustup), `stable-msvc` toolchain | Yes | https://rustup.rs, then `rustup default stable-msvc` |
| Node.js LTS (includes npm) | Yes | https://nodejs.org |
| Git for Windows | Yes | https://git-scm.com |
| VS Code + rust-analyzer + Tauri extensions | Optional | |

## 2. Verify (PowerShell, no admin needed)

```powershell
Get-ComputerInfo -Property OsName, OsVersion, OsBuildNumber, OsArchitecture
(Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue).pv
& "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property displayName
rustup show active-toolchain
rustc --version
cargo --version
node --version
npm --version
git --version
```

Record the results in `docs/ENVIRONMENT.md` when they change.

## 3. Run the app

```powershell
cd apps\desktop
npm ci                 # install exact locked dependencies
npm run tauri dev      # opens the app with hot reload
```

To see the development-only sample devices:

```powershell
$env:VITE_SAMPLE_DEVICES = "true"; npm run tauri dev
```

## 4. Check before committing

```powershell
npm run check          # TypeScript type-check + Vitest + cargo test
```

## 5. Build the installer

```powershell
npm run tauri build
```

Output: `apps\desktop\src-tauri\target\release\bundle\nsis\Uranium Remote_<version>_x64-setup.exe`.
The installer is per-user and needs no administrator rights. It is **unsigned**, so Windows
SmartScreen shows a warning; code signing is a release-phase decision (readiness review D13).

## Where the app keeps its files

| What | Location |
| --- | --- |
| Settings | `%APPDATA%\com.uraniumremote.desktop\settings.json` |
| Logs (7 days, daily files) | `%LOCALAPPDATA%\com.uraniumremote.desktop\logs\` |

Set `URANIUM_LOG=debug` before starting the app for more detailed logs.

## Troubleshooting

- **`Could not resolve host: static.crates.io`** during a Rust build: a DNS timeout on the
  local network. Retry, or run `$env:CARGO_NET_RETRY='10'; cargo fetch` from `apps\desktop\src-tauri`.

## Android app (ADR-009)

The same app builds for Android phones as a controller. Extra tools, all free:

| Tool | How |
| --- | --- |
| Android Studio (includes the SDK and a JDK) | https://developer.android.com/studio |
| SDK Platform 37, Build-Tools 35, NDK 27.2.12479018 | Android Studio > SDK Manager |
| Rust Android targets | `rustup target add aarch64-linux-android armv7-linux-androideabi` |

```powershell
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
$env:NDK_HOME = "$env:ANDROID_HOME\ndk\27.2.12479018"
cd apps\desktop
npx tauri android build --target aarch64 --apk   # release APK, unsigned
npx tauri android dev                             # run on a phone connected with USB debugging
```

Sign release APKs with your own key (`apksigner`); never commit the keystore.
