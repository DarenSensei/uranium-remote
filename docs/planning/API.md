# API and Signaling Specification — Uranium Remote

**Document ID:** UR-API-001  
**Version:** 1.0 — Proposed

## 1. General conventions

- Base path: `/api/v1`
- JSON request and response bodies.
- HTTPS in deployed environments.
- Authenticated endpoints require a valid access token.
- Use consistent error envelopes and request IDs.
- Validate all input server-side.
- Apply rate limits to authentication, pairing, and session requests.
- Never put long-lived secrets in URLs or logs.

## 2. Proposed REST endpoints

| Method | Endpoint | Purpose |
|---|---|---|
| POST | `/auth/login` | Authenticate a user |
| POST | `/auth/logout` | Revoke current login/session |
| POST | `/devices/register` | Begin device registration |
| GET | `/devices` | List authorized devices |
| GET | `/devices/{deviceId}` | View device metadata |
| DELETE | `/devices/{deviceId}` | Revoke/remove a device |
| POST | `/sessions` | Request a session |
| GET | `/sessions/{sessionId}` | Read session state |
| POST | `/sessions/{sessionId}/approve` | Record host approval |
| POST | `/sessions/{sessionId}/reject` | Record host rejection |
| POST | `/sessions/{sessionId}/revoke` | End or revoke a session |

These are proposed contracts; request/response schemas and authorization rules must be completed before coding.

## 3. Session request lifecycle

Suggested states:
`requested → approved → connecting → active → ended`

Alternative terminal states:
`rejected`, `failed`, `revoked`, `expired`.

The server must reject invalid state transitions. Approval must be performed by the authorized host context, not by the requesting controller.

## 4. WebSocket signaling events

Suggested event names:
- `device.online`
- `device.offline`
- `session.request`
- `session.approved`
- `session.rejected`
- `webrtc.offer`
- `webrtc.answer`
- `webrtc.ice_candidate`
- `session.connected`
- `session.disconnected`

Each event should include a version, event ID, session ID where applicable, sender identity, timestamp, and validated payload. The server must verify that the sender is authorized for the referenced device/session.

## 5. Signaling security

- Authenticate the WebSocket connection.
- Authorize every event against the current session.
- Validate message size, type, and schema.
- Rate-limit signaling messages.
- Do not trust client-supplied user or device identity fields.
- Expire session setup credentials.
- Prevent replay where relevant through nonces, timestamps, and state validation.
- Avoid logging SDP or ICE data unless operationally necessary; redact sensitive details.

## 6. WebRTC considerations

- Use ICE to negotiate a network path.
- Use STUN for public address discovery where appropriate.
- Use TURN relay when direct connectivity fails.
- Encrypt media in transit using the selected WebRTC security model.
- Verify peer identity and session authorization independently of the device ID.
- Document relay usage, bandwidth, and operational costs.

Exact message schemas and authentication mechanisms remain open until the transport proof of concept is complete.
