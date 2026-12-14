# Sprint 2 Plan: Device identity and LAN pairing

- **Status:** Complete (2026-12-14). See SPRINT-2-REPORT.md.
- **Inputs:** ADR-002 accepted (media stack locked); D8 answered by the Product Owner on 2026-12-14: **customers pair once**.
- **Out of scope this sprint:** screen streaming inside the app, input control inside the app, Internet/NAT traversal, unattended access.

## Decisions this plan relies on

| Item | Decision | Status |
| --- | --- | --- |
| D8 customer onboarding | Pair once, then reconnect without a new code | PO decision |
| Pairing ≠ unattended access | Every session still shows the attended approve/reject prompt on the host | Project rule (section 6) |
| Identity key | One X25519 static key per Windows user per install | Proposed, ADR-005 |
| Pairing handshake | Noise `XX` (25519, ChaChaPoly, BLAKE2s) plus a 6-digit comparison code shown on both screens | Proposed, ADR-005 |
| Paired reconnect handshake | Noise `KK` (both sides already know each other's key) | Proposed, ADR-005 |
| Secret storage | Private key wrapped with Windows DPAPI (`CryptProtectData`, current-user scope) | Project rule |
| Discovery | mDNS service `_uranium._tcp.local` plus manual IP:port entry | Proposed |

The device ID shown to people is derived from the public key. It is an identifier only and is never accepted as proof of identity.

## Candidate dependencies (versions checked on crates.io 2026-12-14)

| Crate | Version | License | Use |
| --- | --- | --- | --- |
| `snow` | 0.10.3 | Apache-2.0 OR MIT | Noise handshakes and transport encryption |
| `mdns-sd` | 0.22.1 | Apache-2.0 OR MIT | LAN discovery |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | Wipe key material in memory |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | Device ID and fingerprint derivation |
| `windows` | 0.62 (already used in spikes) | MIT OR Apache-2.0 | DPAPI |

Transitive licenses will be checked with `cargo tree` before merge.

## Tasks

| # | Task | Files expected to change | Acceptance criteria |
| --- | --- | --- | --- |
| S2-1 | DPAPI wrapper | `src-tauri/src/secure_store.rs` (new) | Round-trip test passes; stored bytes do not contain the plaintext; corrupted blob returns an error, not a panic |
| S2-2 | Device identity | `src-tauri/src/identity.rs` (new), `lib.rs`, Dashboard page | Key created on first run and reused after restart; device ID and fingerprint shown; private key never written in plaintext or logged |
| S2-3 | Trusted devices store and revoke | `src-tauri/src/trust.rs` (new), Devices page, `sampleDevices.ts` removed from production paths | Paired devices listed from real data; Remove asks for confirmation and deletes the record; a removed device fails the `KK` handshake |
| S2-4 | Pairing protocol library | `src-tauri/src/pairing.rs` (new; kept in the app crate instead of a separate `crates/ur-pairing` to avoid a workspace change this sprint) | Loopback tests: matching codes pair; rejection stores nothing; a man-in-the-middle test shows mismatched codes; unknown key fails `KK` |
| S2-5 | LAN listener and discovery | `src-tauri/src/lan.rs` (new), `build.rs`, `capabilities/default.json` | Host listens only while "Accept connections" is on; discovery lists hosts on the LAN; manual address works; new commands are allow-listed one by one |
| S2-6 | Pairing UI | Pages and a pairing dialog | Host shows a clear request with the requester's name and the 6-digit code with Approve/Reject; controller shows the same code; timeout after 60 s |
| S2-7 | Audit events | `src-tauri/src/audit.rs` (new) | Pairing requested, approved, rejected, timed out and revoked are logged with no keys or codes |
| S2-8 | Documentation | `docs/adr/ADR-005-identity-and-pairing.md`, `docs/sprints/SPRINT-2-REPORT.md`, `SETUP.md` | Docs match the code; firewall behaviour documented |

A developer-only `URANIUM_PROFILE` environment variable will select a separate data folder, so two copies of the app can pair with each other on one PC for testing.

## Risks

- **Windows Firewall prompt.** The per-user installer cannot add firewall rules without admin rights. The first time the host listens, Windows will ask the user. This will be documented rather than worked around.
- **mDNS blocked** on some networks or by the firewall. Manual address entry is the fallback.
- **Code comparison relies on the people.** The 6-digit code only protects against an attacker if both people actually compare it. The UI must make that step hard to skip.
- **DPAPI scope.** A key protected for the current user can be read by malware running as that same user. This is the accepted Windows baseline and will be stated in ADR-005.
- **Two-PC test** still needs a second PC; single-PC testing uses two profiles over loopback.
