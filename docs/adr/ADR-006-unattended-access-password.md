# ADR-006: Unattended access with an owner-set password

- Status: Accepted (requested by the Product Owner, 2026-12-14)
- Related: ADR-005 (identity and pairing), project rule "unattended access must be explicitly configured by the owner, authenticated, auditable and revocable"

## Decision

The owner of a host PC can set an **access password** in Settings > Unattended access.
A PC that is **already paired** with the host and sends the right password starts a
session without the Allow prompt. Without a password set, or when the controller leaves
the field empty, every session still needs the host user to press Allow.

## Security properties

| Property | How |
|---|---|
| Owner opt-in | Off by default. Only someone signed in at the host PC can set it. |
| Two factors | The controller must hold a paired device key (Noise IK, ADR-005) **and** know the password. A Device ID or password alone is not enough. |
| Storage | Argon2id hash with a random salt (`argon2 =0.6.0`, defaults), wrapped with DPAPI (current user), in `access.bin`. The password is never stored or logged. |
| Transport | Sent only inside the encrypted, mutually authenticated Noise channel. Redacted from `Debug` output and zeroised after use. |
| Guessing | After 5 wrong passwords, password checks are refused for 60 s. |
| Visibility | The host window is brought forward with the session banner, and Windows shows its capture border. Nothing is hidden. |
| Audit | `SessionStarted` records "allowed by access password"; wrong or locked-out tries are `SessionDenied`; `AccessPasswordSet` / `AccessPasswordRemoved`. |
| Revocation | Remove the password (Settings), or remove the paired device (Devices). Both take effect for the next connection. |

## Related settings added at the same time

- **Run when I sign in to Windows**: per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  value; no admin rights. The app starts minimised in the taskbar, never hidden.
  The app accepts connections whenever it runs (the on/off switch was removed at the
  Product Owner's request); pairing approval and Allow / access password still gate everything.
- **Show my desktop background to paired PCs** (on by default): paired controllers may
  ask for a 256x144 JPEG of the background *image* (never a screenshot). The controller
  keeps it in `thumbs/` and shows it on the Dashboard tile.

## Limits

- No pre-login or secure-desktop access (out of scope). Unattended access works only while
  a user is signed in and the app is running.
- The password is per host PC, not per controller.
