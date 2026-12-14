# Software Requirements Specification — Uranium Remote

**Document ID:** UR-SRS-001  
**Version:** 1.0 — Draft  
**Status:** Awaiting Product Owner approval

## 1. Purpose

Define the initial functional and non-functional requirements for Uranium Remote, a private Windows remote desktop and technical-support application.

## 2. Product scope

The initial product targets Windows 10/11 and supports authorized remote sessions over LAN and, in later deployment phases, the Internet. Initial development is local and zero-budget. Internet production deployment is not included in the initial local prototype.

## 3. User roles

- **Owner/Admin:** manages the application, devices, policies, and access.
- **Technician/Operator:** initiates authorized support sessions.
- **Host/Customer:** approves or rejects attended access and can end an active session.
- **Unattended device owner:** explicitly configures and can revoke unattended access.

Role permissions must be enforced by the backend and host, not merely hidden in the UI.

## 4. Functional requirements

| ID | Requirement | Priority |
|---|---|---|
| UR-FR-001 | The desktop application shall support Windows 10 and Windows 11 within a documented compatibility matrix. | Must |
| UR-FR-002 | Each registered device shall have a unique, non-secret device identifier. | Must |
| UR-FR-003 | Devices shall be enrolled through an authenticated pairing process. | Must |
| UR-FR-004 | An authorized operator shall be able to request a remote session. | Must |
| UR-FR-005 | An attended host shall display a clear request with approve and reject actions. | Must |
| UR-FR-006 | The host shall be able to end an active attended session. | Must |
| UR-FR-007 | Remote screen viewing shall be available only after successful authorization. | Must |
| UR-FR-008 | Mouse and keyboard control shall be available only when explicitly permitted. | Must |
| UR-FR-009 | The system shall support a LAN connection workflow. | Must |
| UR-FR-010 | The architecture shall support Internet connectivity in a later deployed environment. | Must |
| UR-FR-011 | The application shall display connection and session status. | Must |
| UR-FR-012 | Authorized users shall be able to view registered devices. | Must |
| UR-FR-013 | The owner/admin shall be able to revoke a device or pairing. | Must |
| UR-FR-014 | The system shall maintain session history and security-relevant audit events. | Must |
| UR-FR-015 | Unattended access, if implemented, shall require explicit owner configuration and be revocable. | Later |
| UR-FR-016 | The system shall support secure file transfer with user authorization and validation. | Later |
| UR-FR-017 | The system may support clipboard synchronization with explicit policy controls. | Later |
| UR-FR-018 | The system may support multi-monitor selection and viewing. | Later |
| UR-FR-019 | The system shall provide connection-quality information. | Should |
| UR-FR-020 | The system should attempt bounded reconnection after recoverable network interruption. | Should |

## 5. Non-functional requirements

### Security
- Authenticate users and devices.
- Authorize every session and sensitive operation.
- Use encrypted transport for signaling and media.
- Use short-lived session credentials.
- Protect local secrets using Windows-provided secure storage where appropriate.
- Avoid storing secrets in plaintext.
- Provide revocation and auditability.
- Apply least privilege.

### Privacy
- Attended access must be visible to the host.
- No session recording by default.
- Do not collect or retain unnecessary screen or personal data.
- Document data retention and deletion behavior.

### Performance
Initial targets for evaluation, not guarantees:
- LAN: target 1080p at up to 30 FPS on capable hardware.
- Internet: adaptive quality, initially targeting 720p to 1080p where bandwidth permits.
- LAN interaction latency: target below 100 ms under controlled test conditions.
- Internet interaction latency: target below 250 ms under suitable network conditions.
- Capacity: design toward 10+ simultaneous sessions, then verify with documented hardware and network load tests.

### Compatibility
Maintain a tested Windows 10/11 version and hardware compatibility matrix. Do not claim support for configurations that have not been tested.

### Reliability and maintainability
- Handle disconnects and errors safely.
- Keep modules separated and documented.
- Pin dependencies and review licenses.
- Provide logs that exclude credentials and secrets.
- Automate tests where practical.

## 6. Out of scope

- Non-Windows clients.
- Remote BIOS or pre-boot access.
- UAC secure desktop interaction.
- Security-control bypass or privilege escalation.
- Hidden access or covert monitoring.
- Public self-service account creation.
- Billing and subscription management.

## 7. Acceptance approach

Each requirement must have a test case and result. Acceptance requires a successful build, passing relevant tests, security review, documentation, and Product Owner sign-off. Performance targets require measured evidence.
