# Uranium Remote — Development Roadmap and Sprint Plan

**Document ID:** UR-PLAN-001  
**Version:** 1.0 — Draft  
**Status:** Awaiting Product Owner approval

## 1. Delivery approach

Use short, reviewable development iterations. Each sprint must produce a demonstrable result, pass its acceptance checks, and be reviewed by the Product Owner. Estimates are provisional and must be revised after environment verification.

## 2. Proposed phases

| Phase | Focus | Exit condition |
|---|---|---|
| 0 | Readiness and technical validation | Risks, stack, environment, and architecture reviewed |
| 1 | Desktop foundation and UI shell | Branded Windows desktop app builds and launches |
| 2 | Device identity and LAN pairing | Two local test devices can pair securely |
| 3 | Screen capture and media transport | Authorized screen stream works in controlled test |
| 4 | Input control and attended sessions | Host approval gates remote input |
| 5 | Internet signaling and NAT traversal | Tested Internet connection with relay fallback |
| 6 | File transfer, clipboard, multi-monitor | Each feature passes permission and security tests |
| 7 | Deployment, load, security, and release | Production readiness evidence and owner acceptance |

## 3. Sprint 0 — Readiness review

Tasks:
- Review requirements and scope.
- Validate Tauri/Rust/WebRTC integration feasibility.
- Assess Windows capture and encoding options.
- Define LAN pairing and Internet signaling design.
- Review security boundaries and library licenses.
- Verify local development prerequisites.
- Present architecture decisions for approval.

**Exit criteria:** Product Owner receives a readiness report and explicitly approves the architecture and Sprint 1.

## 4. Sprint 1 — Local desktop foundation

**Goal:** Create a minimal branded Uranium Remote desktop shell. No remote connections or remote-control functionality in this sprint.

| ID | Task | Acceptance criteria |
|---|---|---|
| UR-001 | Initialize private Git repository | Repository has a clean initial commit and documented branching approach |
| UR-002 | Verify Rust toolchain | Rust and Cargo versions are recorded; sample check succeeds |
| UR-003 | Set up Tauri 2 | Minimal Tauri application builds locally |
| UR-004 | Set up React + TypeScript | Frontend type-check and development build succeed |
| UR-005 | Establish folder structure | Agreed project structure exists and is documented |
| UR-006 | Create UI design system | Colors, typography, spacing, buttons, inputs, and status styles documented |
| UR-007 | Build branded dashboard | App opens to a responsive Uranium Remote dashboard |
| UR-008 | Build device-list placeholder | Empty state and sample/mock device presentation are clear; no fake live devices |
| UR-009 | Add local configuration shell | Safe local settings structure exists; no secrets stored in plaintext |
| UR-010 | Add project documentation | README and setup instructions are current |
| UR-011 | Windows build and QA | Build and launch verified on the available Windows test environment |

**Sprint 1 deliverable:** A locally buildable Windows desktop shell with original branding, navigation, dashboard, device-list placeholder, and setup documentation.

**Not included:** account backend, device registration, screen capture, WebRTC, input control, file transfer, unattended access, or cloud deployment.

## 5. Sprint 2 — Device identity and LAN pairing

Potential work:
- Define device key lifecycle.
- Implement local device identity.
- Implement secure pairing handshake.
- Add device registration and revocation.
- Add LAN connection discovery only after threat review.
- Test pairing, replay resistance, and revoked-device behavior.

Exit criteria: two authorized test devices can pair and revoke safely in a controlled LAN test.

## 6. Sprint 3 — Screen capture and media proof of concept

Potential work:
- Implement a Windows capture proof of concept.
- Compare capture APIs and frame performance.
- Evaluate encoding paths.
- Prove a secure WebRTC media stream.
- Measure CPU, GPU, memory, frame rate, and latency.

Exit criteria: controlled screen stream works with documented limitations and measurements.

## 7. Sprint 4 — Attended sessions and input

Potential work:
- Add visible host request/approval.
- Add session permission model.
- Implement authorized input.
- Add visible active-session indicator and disconnect.
- Add audit events and negative authorization tests.

Exit criteria: host approval is required before control and the host can end the session.

## 8. Sprint 5 — Internet connectivity

Potential work:
- Deploy or locally simulate signaling.
- Configure STUN/TURN for testing.
- Implement ICE and relay fallback.
- Test restrictive networks and reconnection.
- Document bandwidth and hosting cost implications.

Exit criteria: Internet scenarios are tested and relay behavior is measurable. Production deployment requires separate approval.

## 9. Sprint 6 — Supporting features

Potential work:
- File transfer with consent and path validation.
- Clipboard synchronization with policy controls.
- Multi-monitor selection.
- Connection quality and adaptive quality controls.

Each feature needs its own acceptance tests and Product Owner review.

## 10. Sprint 7 — Hardening and release

Potential work:
- Compatibility matrix.
- Security assessment and remediation.
- Load testing toward 10+ sessions.
- Installer and update strategy.
- Logging, support, backup, and recovery procedures.
- Release notes and operator/customer documentation.

Exit criteria: measured performance, passed security checks, installation verification, documentation, and Product Owner release acceptance.

## 11. Definition of Done

A task is done only when:
- Acceptance criteria are met.
- Relevant tests are run and results recorded.
- Errors and edge cases are handled.
- Security and privacy implications are reviewed.
- Documentation is updated.
- Changes are committed to Git.
- Product Owner reviews and accepts the deliverable.

## 12. Approval gates

Do not begin implementation until the Product Owner explicitly approves:
1. SRS baseline.
2. Architecture and technology stack.
3. Sprint 1 backlog and acceptance criteria.
4. Sprint 1 implementation authorization.
