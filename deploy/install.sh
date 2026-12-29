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
  "$INSTALL_PATH" install --service --bind "$BIND_ADDR" --yes
else
  "$INSTALL_PATH" doctor || true
  echo ""
  echo "==> Next steps:"
  echo "    Recommended server mode (no usermod needed): sudo dockhand install --service --bind ${BIND_ADDR}"
  echo "    Or grant current user Docker access:          sudo dockhand install --grant-docker-access"
  echo "    Or connect to a remote server via TUI:        dockhand connect http://SERVER_IP:8080 --token dhk_..."
fi
