# ADR-005: Device identity and LAN pairing

- **Status:** Accepted for Sprint 2 (decision D8 "pair once" by the Product Owner, 2026-12-14). Design details proposed by engineering; open to PO review.
- **Code:** `apps/desktop/src-tauri/src/{secure_store,identity,trust,pairing,lan,audit}.rs`

## Context

Customers pair once with the technician's PC, then reconnect later without a new code (D8).
Project rules require cryptographic device identity, no plaintext secrets, visible consent,
and revocation. Every session must still be approved by the person at the host.

## Decision

| Part | Choice |
| --- | --- |
| Identity key | One X25519 static key pair per Windows user per install, created on first run |
| Key storage | Private key stored only as a DPAPI blob (`CryptProtectData`, current-user scope, no UI, per-purpose entropy) in `%LOCALAPPDATA%\com.uraniumremote.desktop\identity.json` |
| Device ID | 9 digits from SHA-256 of the public key. For people to read. Never accepted as proof of identity |
| Fingerprint | 80 bits of SHA-256 of the public key, 5 groups of 4 hex digits |
| Pairing handshake | `Noise_XX_25519_ChaChaPoly_BLAKE2s` with prologue `uranium-remote/pair/v1` |
| Anti-MITM check | Commit-then-reveal of 32-byte random nonces, then a 6-digit code from the handshake hash and both nonces, shown on both screens |
| Consent | Controller person confirms "Codes match"; host person presses "Approve pairing". Both must say yes. 60-second limit; silence = no |
| Trust store | `trusted-devices.json`: public keys, names, role, time, last address. No secrets. Damaged file grants no trust |
| Reconnect | `Noise_IK_25519_ChaChaPoly_BLAKE2s`. Host closes the connection without replying if the controller's key is not trusted as a controller |
| Revocation | Remove on the Devices page deletes the record; the next handshake from that key is refused |
| Transport | TCP 47821, length-prefixed frames, listener open only while "Accept connections" is on |
| Discovery | mDNS `_uranium._tcp.local.` with name and device ID only. Manual IP:port entry as fallback. Host names are not accepted, so DNS cannot redirect a pairing |
| Audit | `audit.log` JSON lines: hosting on/off, pairing requested/approved/rejected/cancelled/failed, device removed, trusted connection accepted, untrusted refused. No keys or codes. Capped at about 2 MiB |

### Why the commit-then-reveal step

Without it, an attacker in the middle could try many ephemeral keys until the two codes
happen to match (one in a million per try, so feasible within 60 seconds). With the
commitment, the code depends on a value the attacker must fix before seeing the other
side's value, so it gets one try: a 1 in 1,000,000 chance.

## Security properties and limits

- **Confirmed by tests:** matching codes on an honest connection; different codes with an attacker in the middle (test `attacker_in_the_middle_produces_different_codes`); refusal of removed or unknown keys; refusal with a wrong host key; the identity file never contains the private key.
- **Depends on people:** the code protects only if both people compare it. The dialog says so and defaults focus to Reject.
- **DPAPI limit:** malware running as the same Windows user can use DPAPI too. This is the Windows baseline, not protection against a compromised account.
- **Pairing is not unattended access.** Trusted reconnect only proves identity; the session approval prompt arrives with Sprint 3 and is always required.
- **LAN only.** No Internet rendezvous yet; that needs the deferred backend (Phase 5).
- **Firewall:** the per-user install cannot add firewall rules. Windows asks the user the first time hosting starts.
- **Not yet done:** key rotation, forward secrecy for stored pairings beyond Noise's per-session keys, Windows 10 test, two-PC test.

## Alternatives considered

- **One-time code per session** (D8 option B): rejected by the PO for this phase.
- **Ed25519 signatures plus TLS:** more moving parts (certificates) for the same result on a LAN.
- **PAKE (SPAKE2) with a typed code:** good, but typing a code is slower for customers than comparing one, and Noise plus comparison was already proven in tests.
