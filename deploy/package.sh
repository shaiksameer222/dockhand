#!/usr/bin/env bash
set -euo pipefail

# Builds Dockhand release artifacts: .tar.gz, .deb, .AppImage, and SHA256SUMS.txt
VERSION="${1:-0.1.0}"
ARCH_DEB="amd64"
ARCH_APP="x86_64"
BIN_SRC="./target/release/dockhand"
OUT_DIR="./dist"
APPIMAGETOOL="${APPIMAGETOOL:-appimagetool}"

if [[ ! -f "$BIN_SRC" ]]; then
  echo "Error: $BIN_SRC not found. Run: DOCKHAND_WEB_BUILD=skip cargo build --release -p dockhand-server"
  exit 1
fi

rm -rf "$OUT_DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$OUT_DIR"

# Stripped binary copy
cp "$BIN_SRC" "$WORK/dockhand"
strip "$WORK/dockhand" || true
chmod 0755 "$WORK/dockhand"

# 1. .tar.gz bundle
TAR_STAGE="$WORK/dockhand-${VERSION}-${ARCH_APP}-linux"
mkdir -p "$TAR_STAGE"
cp "$WORK/dockhand" "$TAR_STAGE/"
cp deploy/install.sh deploy/dockhand.service deploy/dockhand.svg README.md docs/CLI.md "$TAR_STAGE/"
chmod 0755 "$TAR_STAGE/install.sh"
TAR_OUT="$OUT_DIR/dockhand-${VERSION}-${ARCH_APP}-linux.tar.gz"
tar -C "$WORK" -czf "$TAR_OUT" "dockhand-${VERSION}-${ARCH_APP}-linux"
echo "[ok] Built $TAR_OUT"

# 2. .deb package
DEB_ROOT="$WORK/deb"
mkdir -p \
  "$DEB_ROOT/DEBIAN" \
  "$DEB_ROOT/usr/bin" \
  "$DEB_ROOT/lib/systemd/system" \
  "$DEB_ROOT/usr/share/applications" \
  "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps"

cp "$WORK/dockhand" "$DEB_ROOT/usr/bin/dockhand"
cp deploy/dockhand.svg "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/dockhand.svg"

cat >"$DEB_ROOT/lib/systemd/system/dockhand.service" <<'EOF'
[Unit]
Description=Dockhand Docker Control Center
After=network-online.target docker.service
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/bin/dockhand serve --bind 127.0.0.1:8080
Environment=DOCKHAND_DATA_DIR=/var/lib/dockhand
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
ProtectSystem=full
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF

cat >"$DEB_ROOT/usr/share/applications/dockhand.desktop" <<'EOF'
[Desktop Entry]
Name=Dockhand
Comment=Docker Control Center (TUI & Web Server)
Exec=dockhand
Icon=dockhand
Terminal=true
Type=Application
Categories=System;Development;
EOF

INSTALLED_KB="$(du -sk "$DEB_ROOT/usr" "$DEB_ROOT/lib" | awk '{s+=$1} END {print s}')"
cat >"$DEB_ROOT/DEBIAN/control" <<EOF
Package: dockhand
Version: ${VERSION}
Section: admin
Priority: optional
Architecture: ${ARCH_DEB}
Installed-Size: ${INSTALLED_KB}
Maintainer: Shaik Khaja Sameer <shaiksameer2351@gmail.com>
Homepage: https://github.com/shaiksameer222/dockhand
Description: Docker Control Center (Rust Web UI, SSH Tunnel & Interactive TUI)
 Single-binary tool for controlling and monitoring Docker engines locally,
 over agentless SSH tunnels, or remotely via scoped API tokens.
EOF

cat >"$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
mkdir -p /var/lib/dockhand
chmod 0700 /var/lib/dockhand
if command -v systemctl >/dev/null 2>&1; then
  systemctl daemon-reload >/dev/null 2>&1 || true
fi
echo "Dockhand installed! Next steps:"
echo "  Run as service (no usermod needed): sudo systemctl enable --now dockhand"
echo "  Open interactive TUI:               dockhand"
echo "  Diagnose Docker permissions:        dockhand doctor"
EOF
chmod 0755 "$DEB_ROOT/DEBIAN/postinst"

cat >"$DEB_ROOT/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "remove" ] && command -v systemctl >/dev/null 2>&1; then
  systemctl stop dockhand >/dev/null 2>&1 || true
  systemctl disable dockhand >/dev/null 2>&1 || true
fi
EOF
chmod 0755 "$DEB_ROOT/DEBIAN/prerm"

DEB_OUT="$OUT_DIR/dockhand_${VERSION}_${ARCH_DEB}.deb"
dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB_OUT" >/dev/null
echo "[ok] Built $DEB_OUT"

# 3. .AppImage
APPDIR="$WORK/Dockhand.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/icons/hicolor/scalable/apps"
cp "$WORK/dockhand" "$APPDIR/usr/bin/dockhand"
cp deploy/dockhand.svg "$APPDIR/dockhand.svg"
cp deploy/dockhand.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/dockhand.svg"

cat >"$APPDIR/dockhand.desktop" <<'EOF'
[Desktop Entry]
Name=Dockhand
Comment=Docker Control Center (TUI & Web Server)
Exec=dockhand
Icon=dockhand
Terminal=true
Type=Application
Categories=System;Development;
EOF

cat >"$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/dockhand" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

APPIMAGE_OUT="$OUT_DIR/dockhand-${VERSION}-${ARCH_APP}.AppImage"
if [[ -x "$APPIMAGETOOL" ]] || command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
  ARCH="$ARCH_APP" "$APPIMAGETOOL" --appimage-extract-and-run "$APPDIR" "$APPIMAGE_OUT" >/dev/null
  chmod 0755 "$APPIMAGE_OUT"
  echo "[ok] Built $APPIMAGE_OUT"
else
  echo "[warn] appimagetool not found; skipping .AppImage"
  exit 1
fi

# 4. SHA-256 Checksums
(cd "$OUT_DIR" && sha256sum dockhand* > SHA256SUMS.txt)
echo "[ok] Generated $OUT_DIR/SHA256SUMS.txt"
ls -lh "$OUT_DIR"
