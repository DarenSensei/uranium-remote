# ADR-008: Built-in Internet connections through free public servers

- Status: Accepted (Product Owner chose "Public servers, direct only", 2026-12-15)
- Related: ADR-005 (identity and pairing), ADR-006 (access password), ADR-007 (own connection server)

## Context

The Product Owner wants the app to work over the Internet with no setup ("use the app
instantly without setting up anything, use free online servers"). ADR-007 needs a server
that the owner runs. The budget is ₱0 and no accounts may be created on the user's behalf.

## Decision

Every PC is reachable over the Internet out of the box (Settings > Internet, on by default):

1. **Finding a PC:** the app keeps a TLS connection (port 8883) to two free public MQTT
   brokers, `broker.emqx.io` and `broker.hivemq.com`, and listens on an *inbox* topic
   `uranium-remote/v1/<first 128 bits of SHA-256("uranium-remote/inbox/v1" || Device ID)>`.
   A controller opens a tunnel by publishing to that inbox. The two PCs then run the normal
   Uranium Remote protocol (Noise XX pairing / Noise IK sessions) through the broker.
   Each tunnel is a loopback TCP pair inside the app, so the LAN code is unchanged.
2. **Video and input:** go directly between the PCs over WebRTC (DTLS-SRTP video, and a DTLS
   data channel for mouse and keyboard). The host adds a server-reflexive candidate learned
   from free public STUN servers (`stun.l.google.com:19302`, `stun.cloudflare.com:3478`);
   the viewer uses the same STUN servers. The WebRTC fingerprints are exchanged inside the
   Noise channel, so the direct connection is authenticated end to end.
3. **Order of paths:** last LAN address → LAN discovery → built-in online servers → the
   owner's own server (ADR-007), if one is set up. The own server stays as an optional
   fallback and is the only way to get a video relay (TURN).

## Security properties

| Property | How |
|---|---|
| Confidentiality and integrity | Everything through a broker is Noise ciphertext. The broker cannot read or change screens, input, passwords or keys; a changed message breaks the Noise channel. |
| Authentication | Unchanged: pinned device keys after pairing; pairing needs the 6-digit code or the access password **and** the Device ID, which is checked against the handshake key before a password is sent. |
| Broker TLS | rustls 0.23 (ring provider) with Mozilla roots (webpki-roots). Protects against the local network; brokers themselves are untrusted. |
| What brokers can see | That an inbox topic is used, when, from which IP addresses, and message sizes. Topics are hashed Device IDs, but 9-digit IDs are guessable, so this is not secrecy. |
| Abuse | Anyone who knows a Device ID can send connection attempts, exactly as on a LAN; each still needs pairing approval or the access password. Max 32 open tunnels per broker connection. A sequence gap closes the tunnel. |
| Input path | Data channel events go through the same `InputGate` as before (control permission, batch limit, keys released at the end). |

## Limits and risks (Product Owner informed)

- **Public brokers are free test services** with no guarantee and undocumented limits. Measured from
  this office (2026-12-15): about **400 ms round trip** through either broker, and bursts of
  QoS 0 messages are dropped, so large writes are paced (8 KB, 80 ms apart; a 48 KB thumbnail
  takes about 1 s). That is why video and input go direct and only setup goes through brokers.
- **Direct connections fail on some networks** (both sides behind symmetric NAT or strict
  firewalls). This office's NAT keeps the same public port for every STUN server
  (endpoint-independent mapping), which is the good case. There is no free relay without an
  account, so those networks need the owner's own server with TURN (ADR-007).
- If a broker shuts down, the other one is used; if both do, only LAN and the own server work.

## Dependencies added

- `rustls =0.23.36` (Apache-2.0 / ISC / MIT), default features off, `ring` provider.
- `webpki-roots =1.0.4` (CDLA-Permissive-2.0).
- MQTT 3.1.1 client: written in-house (`mqtt.rs`, QoS 0 only, ~350 lines), no new crate.
