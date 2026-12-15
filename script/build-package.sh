#!/usr/bin/env bash
# Build release .tar.gz, SHA256SUMS and .deb into tmp/dist/ (never committed).
# Usage: bash script/build-package.sh
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="$(grep -m1 '^version = ' src/app/Cargo.toml | cut -d'"' -f2)"
# Debian treats '-' as the revision separator (0.5.0-beta.1 > 0.5.0); '~' sorts prereleases below stable.
DEB_VERSION="${VERSION/-/\~}"
ARCH="$(uname -m)"
if [[ "$ARCH" != "x86_64" ]]; then
  echo "Error: packaging currently targets x86_64, got $ARCH" >&2
  exit 1
fi

PKG_NAME="sofadec-${VERSION}-linux-x86_64"
DIST_DIR="$ROOT_DIR/tmp/dist"
STAGE_DIR="$DIST_DIR/$PKG_NAME"
DEB_ROOT="$DIST_DIR/deb-root"

echo "Building SofaDeck v$VERSION (release)"
cargo build --release -p sofadec-app -p sofadec-cli

rm -rf "$STAGE_DIR" "$DEB_ROOT"
mkdir -p "$STAGE_DIR/script" "$STAGE_DIR/doc/assets"

install -m 0755 target/release/sofadec-app "$STAGE_DIR/sofadec-app"
install -m 0755 target/release/sofadec "$STAGE_DIR/sofadec"
strip --strip-unneeded "$STAGE_DIR/sofadec-app" "$STAGE_DIR/sofadec"

install -m 0644 README.md CHANGELOG.md LICENSE DISCLAIMER.md "$STAGE_DIR/"
install -m 0644 script/61-sofadeck.rules script/uinput.conf script/sofadec.desktop "$STAGE_DIR/script/"
install -m 0755 script/install.sh script/install-app.sh "$STAGE_DIR/script/"
install -m 0644 doc/assets/icon.png "$STAGE_DIR/doc/assets/icon.png"

tar -czf "$DIST_DIR/${PKG_NAME}.tar.gz" -C "$DIST_DIR" "$PKG_NAME"

mkdir -p "$DEB_ROOT/DEBIAN" \
  "$DEB_ROOT/usr/bin" \
  "$DEB_ROOT/usr/share/applications" \
  "$DEB_ROOT/usr/share/icons/hicolor/512x512/apps" \
  "$DEB_ROOT/usr/share/doc/sofadec" \
  "$DEB_ROOT/etc/udev/rules.d" \
  "$DEB_ROOT/etc/modules-load.d"

install -m 0755 "$STAGE_DIR/sofadec-app" "$STAGE_DIR/sofadec" "$DEB_ROOT/usr/bin/"
install -m 0644 script/sofadec.desktop "$DEB_ROOT/usr/share/applications/sofadec.desktop"
install -m 0644 doc/assets/icon.png "$DEB_ROOT/usr/share/icons/hicolor/512x512/apps/sofadec.png"
install -m 0644 README.md CHANGELOG.md LICENSE DISCLAIMER.md "$DEB_ROOT/usr/share/doc/sofadec/"
install -m 0644 script/61-sofadeck.rules "$DEB_ROOT/etc/udev/rules.d/61-sofadeck.rules"
install -m 0644 script/uinput.conf "$DEB_ROOT/etc/modules-load.d/sofadec-uinput.conf"

INSTALLED_SIZE="$(du -sk "$DEB_ROOT/usr" | cut -f1)"
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: sofadec
Version: ${DEB_VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: GitHubNull <githubnull@users.noreply.github.com>
Installed-Size: ${INSTALLED_SIZE}
Depends: libc6, libstdc++6, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libdbus-1-3, libssl3t64 | libssl3
Recommends: pulseaudio-utils
Description: Chromecast Voice Remote shortcut panel for Linux X11
 SofaDeck turns a Google Chromecast Voice Remote into a PC shortcut panel
 with evdev capture, uinput injection, per-app profiles, voice capture,
 virtual microphone and offline SenseVoice speech recognition.
EOF

cat > "$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
  modprobe uinput 2>/dev/null || true
  groupadd -f uinput
  if [ -n "${SUDO_USER:-}" ] && [ "$SUDO_USER" != "root" ]; then
    usermod -aG uinput,input "$SUDO_USER" || true
  fi
  udevadm control --reload-rules 2>/dev/null || true
  udevadm trigger --subsystem-match=input --action=add 2>/dev/null || true
  udevadm trigger --subsystem-match=misc --action=add 2>/dev/null || true
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t /usr/share/icons/hicolor 2>/dev/null || true
  fi
fi
EOF
chmod 0755 "$DEB_ROOT/DEBIAN/postinst"

dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DIST_DIR/sofadec_${VERSION}_amd64.deb"
rm -rf "$DEB_ROOT"

(cd "$DIST_DIR" && sha256sum "${PKG_NAME}.tar.gz" "sofadec_${VERSION}_amd64.deb" > SHA256SUMS)

ls -lh "$DIST_DIR/${PKG_NAME}.tar.gz" "$DIST_DIR/sofadec_${VERSION}_amd64.deb"
cat "$DIST_DIR/SHA256SUMS"
