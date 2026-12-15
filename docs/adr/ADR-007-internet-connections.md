# ADR-007: Internet connections through a self-hosted, open-source connection server

- Status: Accepted (Product Owner: "use a free and opensource", 2026-12-15)
- Related: ADR-005 (identity, pairing, end-to-end encryption), ADR-006 (access password)

## Context

On a LAN, PCs find each other with mDNS and connect directly. Over the Internet most PCs
sit behind home routers or carrier-grade NAT (CGNAT, common with Philippine ISPs), so
neither side can accept a direct incoming connection. Something with a public address is
needed to introduce the two PCs. The PO asked for a free and open-source solution with no
paid or third-party service.

## Decision

1. **Our own connection server** (`apps/relay`, Rust, MIT/Apache dependencies only). It:
   - authenticates every app by its device key (Noise_IK; the app pins the server key
     from the server link `uranium://HOST:PORT#<key>`), so a Device ID cannot be claimed
     by another PC;
   - keeps a control connection from each host, and on request joins a controller's
     connection to the host's (a TCP pipe);
   - never sees content: the piped bytes are the normal Uranium Remote protocol, which is
     end-to-end encrypted and authenticated between the two PCs (ADR-005). Pairing still
     needs approval on the host; sessions still need Allow or the access password;
   - requires an access code (recommended) so strangers cannot use it;
   - hands out short-lived TURN credentials (12 h, coturn `use-auth-secret` HMAC scheme).
2. **coturn** (BSD-3) relays the video only when the two PCs cannot reach each other
   directly. The viewer gets TURN credentials; the host answers ICE checks from its LAN
   socket, which works through any NAT that allows outgoing UDP.
3. The app tries, in order: last known LAN address, mDNS lookup by Device ID, then the
   connection server.

## Where it runs

Any always-on machine with a public IP: one of the PO's own PCs (needs a public IP and
port forwarding: TCP 47900, UDP/TCP 3478, UDP 49160-49200), or later a free cloud VM.
The app does not change between the two. **CGNAT blocks the self-hosted option**; check
first (router WAN IP vs. https://api.ipify.org).

## Costs and limits

- Bandwidth: control traffic is tiny. Relayed video is about 8 Mbit/s per session
  (~3.6 GB/hour) and only when no direct path exists.
- Direct peer-to-peer over the Internet is attempted, but the host currently offers only
  its LAN candidate, so most Internet sessions will use the relay. Adding a server-reflexive
  candidate for the host is a follow-up.
- The server key file (`relay-data/server_key.hex`) is the server's identity: keep it private
  and back it up. Losing it means re-pasting a new server link on every PC.
- Developer switches (debug builds only): `URANIUM_FORCE_INTERNET=1` skips LAN paths,
  `URANIUM_FORCE_RELAY=1` forces video through TURN.
