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
The installer is per-user and needs no administrator rights.

### Digital signature (free, self-signed)

Release builds are signed as **Engr. Arward Daren Nebrea** with a free self-signed certificate.
Create the certificate once on the PC that builds releases:

```powershell
powershell -ExecutionPolicy Bypass -File apps\desktop\src-tauri\scripts\new-signing-cert.ps1
```

The private key stays in your Windows certificate store (current user, not exportable) and is never
saved as a file or committed. After that, `npm run tauri build` signs the app, the uninstaller and the
installer automatically. On a PC without the certificate the build still works, unsigned, with a warning.

Check a signature:

```powershell
Get-AuthenticodeSignature ".\apps\desktop\src-tauri\target\release\bundle\nsis\*.exe" | Format-List Status, SignerCertificate
```

What a self-signed signature does and does not do:

- Your name appears in the file's **Properties > Digital Signatures** tab, and anyone can tell if the
  file was changed after signing.
- Windows does not know your certificate, so other PCs still see "Unknown publisher" and a SmartScreen
  warning. A customer who wants your name shown can import `signing\Uranium-Remote-Publisher.cer`
  once (current user: Trusted Root and Trusted Publishers). Only do that on PCs you manage.
- Removing the warning for everyone needs a paid certificate from a public certificate authority
  (cheapest seen in Dec 2026: Certum Open Source, about EUR 25 to 69 a year). The build would use it
  with no code change other than the certificate lookup in `scripts/sign-windows.ps1`.

## Where the app keeps its files

| What | Location |
| --- | --- |
| Settings | `%APPDATA%\com.uraniumremote.desktop\settings.json` |
| Logs (7 days, daily files) | `%LOCALAPPDATA%\com.uraniumremote.desktop\logs\` |

Set `URANIUM_LOG=debug` before starting the app for more detailed logs.

## Troubleshooting

- **`Could not resolve host: static.crates.io`** during a Rust build: a DNS timeout on the
  local network. Retry, or run `$env:CARGO_NET_RETRY='10'; cargo fetch` from `apps\desktop\src-tauri`.
