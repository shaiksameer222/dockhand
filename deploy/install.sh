#!/usr/bin/env bash
set -euo pipefail

# Dockhand Installer — installs the single Rust binary and optional systemd service.
# Usage:
#   ./deploy/install.sh                  # installs from ./target/release/dockhand (or debug)
#   ./deploy/install.sh --service        # also installs & starts systemd service (127.0.0.1:8080)
#   ./deploy/install.sh --bind 0.0.0.0:8080 --service
#   ./deploy/install.sh --from /path/to/dockhand

BIN_SRC=""
INSTALL_SERVICE=0
BIND_ADDR="127.0.0.1:8080"
INSTALL_PATH="/usr/local/bin/dockhand"
DATA_DIR="/var/lib/dockhand"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --from) BIN_SRC="$2"; shift 2 ;;
    --service) INSTALL_SERVICE=1; shift ;;
    --bind) BIND_ADDR="$2"; shift 2 ;;
    --install-path) INSTALL_PATH="$2"; shift 2 ;;
    --data-dir) DATA_DIR="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--from <binary>] [--service] [--bind <addr:port>] [--install-path <path>] [--data-dir <dir>]"
      exit 0
      ;;
    *) echo "Unknown argument: $1"; exit 1 ;;
  esac
done

if [[ -z "$BIN_SRC" ]]; then
  if [[ -f "./target/release/dockhand" ]]; then
    BIN_SRC="./target/release/dockhand"
  elif [[ -f "./target/debug/dockhand" ]]; then
    BIN_SRC="./target/debug/dockhand"
  elif [[ -f "./dockhand" ]]; then
    BIN_SRC="./dockhand"
  else
    echo "Error: dockhand binary not found. Run 'make build' first or pass --from <path>."
    exit 1
  fi
fi

echo "==> Installing $BIN_SRC -> $INSTALL_PATH"
install -m 0755 "$BIN_SRC" "$INSTALL_PATH"
"$INSTALL_PATH" version

if [[ "$INSTALL_SERVICE" -eq 1 ]]; then
  if ! command -v systemctl >/dev/null 2>&1; then
    echo "Error: systemctl not found; cannot install systemd unit."
    exit 1
  fi
  echo "==> Creating data directory $DATA_DIR"
  mkdir -p "$DATA_DIR"
  chmod 0700 "$DATA_DIR"

  cat >/etc/systemd/system/dockhand.service <<EOF
[Unit]
Description=Dockhand Docker Control Center
After=network-online.target docker.service
Wants=network-online.target

[Service]
Type=simple
ExecStart=${INSTALL_PATH} serve --bind ${BIND_ADDR}
Environment=DOCKHAND_DATA_DIR=${DATA_DIR}
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
ProtectSystem=full
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF

  systemctl daemon-reload
  systemctl enable --now dockhand
  echo "==> dockhand.service installed and started on ${BIND_ADDR}"
  echo "    Check logs (including bootstrap setup token if bound non-loopback):"
  echo "    journalctl -u dockhand -n 30"
else
  echo "==> Done! Run on this system:"
  echo "    dockhand serve --bind ${BIND_ADDR}"
  echo "    Or connect from another machine using a PAT token (dhk_...):"
  echo "    dockhand remote add myserver http://SERVER_IP:8080 --token dhk_..."
  echo "    dockhand ps"
fi
