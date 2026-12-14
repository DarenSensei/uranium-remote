# Sprint 2 Report: Device identity and LAN pairing

- **Dates:** 2026-12-14
- **Result:** Complete. Pairing confirmed working by the Product Owner on their PC.
- **Design:** [ADR-005](../adr/ADR-005-identity-and-pairing.md)

## Delivered

| # | Task | Status |
| --- | --- | --- |
| S2-1 | DPAPI secret storage (`secure_store.rs`) | Done |
| S2-2 | Device identity, 9-digit Device ID and fingerprint on the Dashboard | Done |
| S2-3 | Trusted devices list with confirmed Remove | Done |
| S2-4 | Pairing protocol: Noise XX, commit-then-reveal, 6-digit comparison code; reconnect with Noise IK | Done (in `pairing.rs`, not a separate crate) |
| S2-5 | Hosting toggle (TCP 47821), mDNS discovery, pairing by IP address | Done |
| Added | Pair and reconnect by Device ID on the LAN (PO request) | Done |
| S2-6 | Pairing dialog on both sides, Devices page on real data | Done |
| S2-7 | Audit log (`audit.log`) | Done |
| S2-8 | ADR-005, this report | Done |

## Verification (run on the PO's PC, Windows 11)

| Check | Result |
| --- | --- |
| `cargo test` | 41 passed, 0 failed |
| `tsc --noEmit` | Clean |
| Vitest | 7 passed |
| `tauri build --debug --no-bundle` | Built |
| Two app copies on one PC (`URANIUM_PROFILE`) | mDNS discovery found the host; controller showed the code dialog; PO completed pairing and reported it working |

Tests include: attacker in the middle gets different codes; removed device is refused; wrong host key fails; wrong Device ID at an address cancels pairing and stores nothing; the identity file never contains the private key.

## Product Owner decisions this sprint

- D8: customers pair once.
- ADR-002 media stack locked.
- Device ID connections are LAN only for now; Internet lookup deferred.

## Known gaps

- Not tested on two physical PCs or on Windows 10.
- Release installer not rebuilt this sprint.
- Pairing does not grant sessions: screen viewing and control arrive in Sprint 3 with a per-session approval prompt.
