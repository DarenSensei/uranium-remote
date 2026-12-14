# System Architecture — Uranium Remote

**Document ID:** UR-ARCH-001  
**Version:** 1.0 — Proposed  
**Status:** Requires technical validation and Product Owner approval

## 1. Architecture goals

- Secure, maintainable Windows remote support.
- Separate user interface, Windows-specific capabilities, signaling, and identity services.
- Prefer direct peer-to-peer media when possible.
- Keep initial development local and free.
- Support a future hosted deployment without making cloud infrastructure a prerequisite for the first UI milestone.

## 2. Proposed stack

| Layer | Proposal | Validation required |
|---|---|---|
| Desktop shell | Tauri 2 | Windows packaging, permissions, native integration |
| UI | React + TypeScript | UI architecture and accessibility |
| Styling | Tailwind CSS | Build and design-system setup |
| Native core | Rust | Windows API and crate maturity |
| Backend | Node.js + TypeScript | API and operational model |
| API | REST | Authentication and authorization design |
| Signaling | WebSocket | Secure event protocol and reconnect behavior |
| Media | WebRTC | Rust/Tauri integration and codec support |
| NAT traversal | STUN/TURN | Internet test plan and relay costs |
| Database | PostgreSQL | Local development and migrations |
| Local services | Docker Compose | Windows setup feasibility |
| Tests | Vitest, Rust tests, Playwright | Appropriate coverage and CI setup |

## 3. Logical components

1. **Controller UI:** device list, connection workflow, session controls, settings, and history.
2. **Host UI:** incoming request, approval/rejection, active-session indicator, and disconnect control.
3. **Remote engine:** screen capture, encoding, transport, and authorized input.
4. **Backend API:** authentication, device registry, pairing, permissions, and session metadata.
5. **Signaling service:** exchanges WebRTC offer/answer and ICE candidate messages.
6. **STUN/TURN:** assists NAT traversal; TURN relays media only when necessary.
7. **Database:** stores user/device metadata, pairing state, session metadata, and audit records.

## 4. Connection flow (conceptual)

1. Operator signs in and selects an enrolled device.
2. Controller requests a session through the backend.
3. Host receives a visible request.
4. Host approves or rejects.
5. If approved, the peers exchange signaling messages.
6. ICE connectivity checks attempt a suitable network path.
7. Media flows peer-to-peer when possible; otherwise a configured TURN relay may be used.
8. Session ends when either party disconnects or authorization is revoked.
9. Session metadata and relevant audit events are recorded.

Unattended access is a separate later workflow and must not reuse attended approval assumptions.

## 5. Windows implementation considerations

- Screen capture: evaluate Windows Graphics Capture and DXGI Desktop Duplication for supported Windows versions and capture scenarios.
- Encoding: evaluate Media Foundation and hardware H.264 encoding; document fallback behavior.
- Input: use documented Windows input APIs only after authorization. Define how desktop/session boundaries affect input.
- Secrets: use DPAPI or another Windows-appropriate protected storage mechanism.
- Service architecture: if a Windows service is required, separate privileged service responsibilities from the interactive user-session UI. Define IPC authentication and authorization. Do not run the entire UI as an elevated service.
- Secure desktop/UAC/pre-login access is out of scope.

## 6. Repository proposal

```text
uranium-remote/
├── apps/
│   └── desktop/
│       ├── src/
│       │   ├── components/
│       │   ├── pages/
│       │   ├── layouts/
│       │   ├── hooks/
│       │   ├── services/
│       │   └── types/
│       └── src-tauri/
│           ├── src/
│           ├── capabilities/
│           └── Cargo.toml
├── crates/
│   ├── remote-core/
│   ├── screen-capture/
│   ├── input-control/
│   ├── video-encoder/
│   ├── transport/
│   └── device-identity/
├── backend/
│   ├── api/
│   ├── signaling/
│   ├── auth/
│   ├── device-registry/
│   └── session-manager/
├── packages/
│   └── shared-types/
├── infrastructure/
│   ├── docker/
│   ├── database/
│   └── coturn/
├── docs/
├── tests/
└── README.md
```

This is a starting proposal, not a mandate. Claude should recommend a simpler structure if it reduces integration risk.

## 7. Architecture risks

- WebRTC integration across Rust and Tauri may be complex; prove it before committing.
- Hardware capture/encoding behavior varies by Windows version and GPU.
- Internet access requires reachable signaling infrastructure; TURN relay can incur meaningful bandwidth costs.
- Windows service and interactive-session boundaries are security-sensitive.
- A 10+ session target depends on CPU/GPU, bandwidth, relay ratio, and session quality.
- A zero-cost local prototype cannot demonstrate all real-world Internet NAT conditions.

## 8. Architecture decision process

For each significant decision, record:
- Decision ID and date.
- Context and constraints.
- Options considered.
- Selected option and rationale.
- Security and licensing impact.
- Consequences and migration path.
- Product Owner approval status.

No proposal in this document is final until approved.
