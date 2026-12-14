# Security and Privacy Requirements — Uranium Remote

**Document ID:** UR-SEC-001  
**Version:** 1.0 — Baseline proposal

## 1. Security objectives

Protect hosts, operators, customer data, device identity, and remote sessions against unauthorized access, impersonation, interception, misuse, and accidental exposure.

## 2. Mandatory controls

### Identity and authentication
- Authenticate operators before allowing device management or session requests.
- Use strong password hashing if passwords are used.
- Prefer MFA or passkeys where feasible.
- Use cryptographic device identity.
- Keep private keys on the device in protected storage.
- A device ID must never be treated as proof of identity.

### Authorization and consent
- Enforce authorization on the backend and host.
- Attended sessions require a visible approval prompt.
- The host can reject or end a session.
- Input control and file transfer should be separately permissioned.
- Unattended access must be explicitly configured by the owner, narrowly scoped, logged, and revocable.
- Provide a clear indication while a session is active.

### Transport and secrets
- Encrypt signaling and media in transit.
- Use short-lived, scoped session credentials.
- Store token hashes where server-side token verification is needed.
- Protect local secrets using DPAPI or another appropriate OS-backed facility.
- Never log passwords, private keys, raw refresh tokens, or session secrets.

### Least privilege
- Do not run the full desktop UI elevated by default.
- Separate privileged components from user-facing components.
- Authenticate and authorize local IPC between components.
- Keep Windows secure desktop, UAC bypass, and pre-login access out of scope.

### Audit and privacy
- Record session requests, approvals, rejections, revocations, and security-relevant changes.
- Do not record screen content by default.
- Provide retention and deletion policies.
- Minimize personal data in logs.
- Make session state visible to the host.

### File transfer (later phase)
- Require explicit permission.
- Validate destination paths and filenames.
- Prevent path traversal.
- Apply size limits and safe temporary-file handling.
- Report transfer progress and completion.
- Do not execute transferred files automatically.

## 3. Threat model

| Threat | Example | Baseline mitigation |
|---|---|---|
| Unauthorized access | Unknown operator requests control | Authentication, host approval, authorization |
| Device impersonation | Attacker claims a known device ID | Cryptographic device identity |
| Session hijacking | Attacker reuses session credentials | Short-lived scoped credentials, secure transport, revocation |
| Token theft | Refresh token exposed in logs | Token hashing, secure storage, log redaction |
| Signaling abuse | Forged or oversized events | Authenticated WebSocket, schema validation, rate limits |
| Malicious file transfer | Path traversal or unsafe file | Consent, path validation, size limits |
| Account compromise | Stolen technician account | MFA, least privilege, audit alerts, revocation |
| Unattended-access misuse | Persistent access without owner awareness | Explicit opt-in, visible settings, scoped policy, audit, revoke |
| Privilege abuse | Remote process runs with excessive rights | Least privilege, no default elevation, documented boundaries |

## 4. Security acceptance checks

Before release, verify:
- Unauthenticated users cannot list devices or request sessions.
- A device ID alone cannot authorize a connection.
- Attended requests can be rejected.
- A host can terminate a session.
- Revoked devices and credentials cannot reconnect.
- Session permissions are enforced.
- Secrets are absent from logs and plaintext database fields.
- Invalid signaling messages are rejected.
- File transfer controls pass traversal and boundary tests before that feature ships.
- Security-relevant actions are auditable.

## 5. Incident response basics

Document how to:
1. Revoke a compromised user account.
2. Revoke a device identity and all its pairings.
3. Terminate active sessions.
4. Rotate affected credentials and keys.
5. Preserve relevant audit events.
6. Notify affected customers where required.

This is a baseline, not a formal security certification. Conduct a security review before any Internet-facing production release.
