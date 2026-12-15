Uranium Remote connection server (uranium-relay)

Lets Uranium Remote PCs reach each other by Device ID over the Internet. It only
introduces PCs and pipes their already end-to-end encrypted connection; it cannot see
screens, input or passwords. See docs/adr/ADR-007-internet-connections.md.

Options
  --listen ADDR             Address to listen on (default 0.0.0.0:47900, TCP)
  --public-address HOST:PORT  Address the PCs use to reach this server (shown in the link)
  --data DIR                Folder for the server key (default ./relay-data). Keep private.
  --access-code-file FILE   File holding an access code (12+ characters). Recommended:
                            without it, anyone who knows the address can use the server.
  --turn-url URL            TURN server for video relay, e.g. turn:HOST:3478 (repeatable)
  --turn-secret-file FILE   coturn "static-auth-secret" (12+ characters)

On start it prints a server link like  uranium://HOST:47900#<key>.
Paste that link and the access code into Settings > Internet on each PC.

Ports to open: TCP 47900 (this server); for video relay also UDP/TCP 3478 and
UDP 49160-49200 (coturn, if used).
