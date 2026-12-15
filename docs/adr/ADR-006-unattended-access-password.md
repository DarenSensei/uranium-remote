# ADR-006: Unattended access with an owner-set password

- Status: Accepted (requested by the Product Owner, 2026-12-14)
- Related: ADR-005 (identity and pairing), project rule "unattended access must be explicitly configured by the owner, authenticated, auditable and revocable"

## Decision

The owner of a host PC can set an **access password** in Settings > Unattended access.
A PC that is **already paired** with the host and sends the right password starts a
session without the Allow prompt. Without a password set, or when the controller leaves
the field empty, every session still needs the host user to press Allow.

**Amended 2026-12-15 (Product Owner decision: "Yes, with the access password"):** a PC that is
not yet paired can also pair using the access password, so a home PC can be set up with
nobody there. See "Pairing with the access password" below.

## Security properties

| Property | How |
|---|---|
| Owner opt-in | Off by default. Only someone signed in at the host PC can set it. |
| What it takes | A paired PC needs its paired device key (Noise IK, ADR-005) **and** the password. A new PC needs the host's Device ID **and** the password (and, over the Internet, the connection server's access code). The Device ID alone is never enough. |
| Storage | Argon2id hash with a random salt (`argon2 =0.6.0`, defaults), wrapped with DPAPI (current user), in `access.bin`. The password is never stored or logged. |
| Transport | Sent only inside the encrypted, mutually authenticated Noise channel. Redacted from `Debug` output and zeroised after use. |
| Guessing | After 5 wrong passwords, password checks are refused for 60 s. |
| Visibility | The host window is brought forward with the session banner, and Windows shows its capture border. Nothing is hidden. |
| Audit | `PairingApproved` records "approved by access password" and a refused password is `PairingRejected`; `SessionStarted` records "allowed by access password"; wrong or locked-out tries are `SessionDenied`; `AccessPasswordSet` / `AccessPasswordRemoved`. |
| Revocation | Remove the password (Settings), or remove the paired device (Devices). Both take effect for the next connection. |

## Pairing with the access password

- The controller types the host's **Device ID** and the password. The password is sent only
  after the Noise XX handshake shows a key whose Device ID matches the one typed, so a spoofed
  LAN announcement or a wrong address never receives it. A password without a Device ID is refused
  in the app.
- The host checks it with the same Argon2id check and 5-try / 60 s lockout as sessions. With the
  right password the pairing is approved without the 6-digit code prompt; otherwise nothing is stored.
- The SAS code comparison is skipped in this mode: the typed Device ID (derived from the host key)
  plays the role of the code. The trade-off, accepted by the Product Owner, is that anyone who learns
  the password and the Device ID can pair. Use a strong password and remove unknown PCs in Devices.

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
