#!/usr/bin/env bash
# Uranium Remote connection server: one-command install for Ubuntu 22.04 / 24.04
# (target: an Oracle Cloud "Always Free" VM). Safe to run again: it keeps the
# existing server key, access code and TURN secret, and only rebuilds and restarts.
#
#   curl -fsSL https://raw.githubusercontent.com/DarenSensei/uranium-remote/main/apps/relay/deploy/setup-ubuntu.sh | sudo bash
#
# Optional settings (put them before "bash", e.g. "sudo PUBLIC_IP=1.2.3.4 bash"):
#   PUBLIC_IP   the VM's public IP (default: looked up from api.ipify.org)
#   BRANCH      git branch to build (default: main)
#   NO_TURN=1   skip coturn (video then only works when the two PCs reach each other directly)
set -euo pipefail

REPO="https://github.com/DarenSensei/uranium-remote.git"
BRANCH="${BRANCH:-main}"
RELAY_PORT=47900
TURN_PORT=3478
TURN_MIN=49160
TURN_MAX=49200
SRC=/opt/uranium-remote
ETC=/etc/uranium-relay
DATA=/var/lib/uranium-relay
export RUSTUP_HOME=/opt/rust CARGO_HOME=/opt/rust/cargo
export PATH="$CARGO_HOME/bin:$PATH"

say() { printf '\n==> %s\n' "$*"; }
[ "$(id -u)" -eq 0 ] || { echo "Run with sudo."; exit 1; }

say "Installing packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y git curl build-essential pkg-config openssl iptables-persistent
[ "${NO_TURN:-0}" = 1 ] || apt-get install -y coturn

# Small VMs (1 GB RAM) run out of memory while compiling: add a 2 GB swap file once.
if [ "$(awk '/MemTotal/ {print $2}' /proc/meminfo)" -lt 2000000 ] && ! swapon --show | grep -q /swapfile; then
  say "Adding a 2 GB swap file (this VM has little memory)"
  fallocate -l 2G /swapfile && chmod 600 /swapfile && mkswap /swapfile && swapon /swapfile
  grep -q '^/swapfile' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
fi

say "Installing Rust (rustup, stable)"
if ! command -v cargo >/dev/null; then
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path
fi
rustup update stable >/dev/null

say "Getting the source ($BRANCH)"
if [ -d "$SRC/.git" ]; then
  git -C "$SRC" fetch --depth 1 origin "$BRANCH" && git -C "$SRC" reset --hard FETCH_HEAD
else
  git clone --depth 1 --branch "$BRANCH" "$REPO" "$SRC"
fi

say "Building the connection server (a few minutes; longer on the smallest VM)"
cargo build --release --locked --manifest-path "$SRC/apps/relay/Cargo.toml"
install -m 755 "$SRC/apps/relay/target/release/uranium-relay" /usr/local/bin/uranium-relay

say "Creating the service user and secrets (kept if they already exist)"
id uranium-relay >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin uranium-relay
install -d -m 750 -o root -g uranium-relay "$ETC"
install -d -m 700 -o uranium-relay -g uranium-relay "$DATA"
gen() { openssl rand -base64 33 | tr -d '/+=\n' | cut -c1-28; }
[ -s "$ETC/code.txt" ] || gen > "$ETC/code.txt"
[ -s "$ETC/turn.txt" ] || gen > "$ETC/turn.txt"
chown root:uranium-relay "$ETC/code.txt" "$ETC/turn.txt"
chmod 640 "$ETC/code.txt" "$ETC/turn.txt"

PUBLIC_IP="${PUBLIC_IP:-$(curl -fsS https://api.ipify.org)}"
PRIVATE_IP="$(ip -4 route get 1.1.1.1 | awk '{for(i=1;i<=NF;i++) if($i=="src") print $(i+1)}')"
echo "Public IP: $PUBLIC_IP   Private IP: $PRIVATE_IP"

TURN_ARGS=""
if [ "${NO_TURN:-0}" != 1 ]; then
  say "Configuring coturn (video relay when a direct path fails)"
  cat > /etc/turnserver.conf <<EOF
# Written by Uranium Remote setup-ubuntu.sh
listening-port=$TURN_PORT
listening-ip=$PRIVATE_IP
relay-ip=$PRIVATE_IP
external-ip=$PUBLIC_IP/$PRIVATE_IP
min-port=$TURN_MIN
max-port=$TURN_MAX
realm=uranium-remote
use-auth-secret
static-auth-secret=$(cat "$ETC/turn.txt")
fingerprint
no-tls
no-dtls
no-cli
no-multicast-peers
# Never relay into private or local networks.
denied-peer-ip=0.0.0.0-0.255.255.255
denied-peer-ip=10.0.0.0-10.255.255.255
denied-peer-ip=100.64.0.0-100.127.255.255
denied-peer-ip=127.0.0.0-127.255.255.255
denied-peer-ip=169.254.0.0-169.254.255.255
denied-peer-ip=172.16.0.0-172.31.255.255
denied-peer-ip=192.168.0.0-192.168.255.255
syslog
simple-log
EOF
  chown root:turnserver /etc/turnserver.conf 2>/dev/null || true
  chmod 640 /etc/turnserver.conf
  if [ -f /etc/default/coturn ]; then sed -i 's/^#\?TURNSERVER_ENABLED=.*/TURNSERVER_ENABLED=1/' /etc/default/coturn; fi
  systemctl enable coturn >/dev/null
  systemctl restart coturn
  TURN_ARGS="--turn-url turn:$PUBLIC_IP:$TURN_PORT --turn-url turn:$PUBLIC_IP:$TURN_PORT?transport=tcp --turn-secret-file $ETC/turn.txt"
fi

say "Installing the uranium-relay service"
cat > /etc/systemd/system/uranium-relay.service <<EOF
[Unit]
Description=Uranium Remote connection server
After=network-online.target
Wants=network-online.target

[Service]
User=uranium-relay
Group=uranium-relay
ExecStart=/usr/local/bin/uranium-relay --listen 0.0.0.0:$RELAY_PORT --public-address $PUBLIC_IP:$RELAY_PORT --data $DATA --access-code-file $ETC/code.txt $TURN_ARGS
Restart=always
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
PrivateDevices=true
ReadWritePaths=$DATA
ReadOnlyPaths=$ETC

[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl enable uranium-relay >/dev/null
systemctl restart uranium-relay

say "Opening the VM's own firewall (Oracle's cloud firewall is opened separately, see the guide)"
open_port() { # proto port
  iptables -C INPUT -p "$1" --dport "$2" -j ACCEPT 2>/dev/null || iptables -I INPUT 1 -p "$1" --dport "$2" -j ACCEPT
}
open_port tcp "$RELAY_PORT"
if [ "${NO_TURN:-0}" != 1 ]; then
  open_port udp "$TURN_PORT"
  open_port tcp "$TURN_PORT"
  open_port udp "$TURN_MIN:$TURN_MAX"
fi
netfilter-persistent save >/dev/null

sleep 2
systemctl is-active --quiet uranium-relay || { echo "The service did not start:"; journalctl -u uranium-relay -n 30 --no-pager; exit 1; }
LINK="$(journalctl -u uranium-relay -n 50 --no-pager | grep -o 'uranium://[^ ]*' | tail -n 1 || true)"

cat <<EOF

==========================================================================
 Uranium Remote connection server is running.

 Paste these two into Settings > Internet on EACH PC:

   Server link : ${LINK:-"(not found yet: run  sudo journalctl -u uranium-relay | grep uranium://)"}
   Access code : $(cat "$ETC/code.txt")

 Keep the access code private. Show them again any time with:
   sudo journalctl -u uranium-relay | grep uranium://
   sudo cat $ETC/code.txt
==========================================================================
EOF
