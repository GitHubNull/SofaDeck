#!/usr/bin/env bash
# Install SofaDeck binaries, application launcher and icons.
# Default installs per-user under ~/.local (no root required).
# Usage: bash script/install-app.sh [--prefix /usr/local] [--dry-run]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PKG_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PREFIX=""
DRY_RUN=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix)
      [[ $# -ge 2 ]] || { echo "Error: --prefix requires a path" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      echo "Usage: bash $0 [--prefix /usr/local] [--dry-run]"
      exit 0
      ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [[ -n "$PREFIX" ]]; then
  BIN_DIR="$PREFIX/bin"
  DATA_DIR="$PREFIX/share"
else
  BIN_DIR="${HOME}/.local/bin"
  DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}"
fi

run() {
  if [[ "$DRY_RUN" -eq 1 ]]; then
    printf '[dry-run]'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

for bin in sofadec-app sofadec; do
  [[ -x "$PKG_DIR/$bin" ]] || { echo "Error: $PKG_DIR/$bin not found or not executable." >&2; exit 1; }
done

echo "Installing SofaDeck binaries to $BIN_DIR"
run install -d -m 0755 "$BIN_DIR"
run install -m 0755 "$PKG_DIR/sofadec-app" "$BIN_DIR/sofadec-app"
run install -m 0755 "$PKG_DIR/sofadec" "$BIN_DIR/sofadec"

echo "Installing application launcher and icons to $DATA_DIR"
run install -d -m 0755 "$DATA_DIR/applications" "$DATA_DIR/icons/hicolor/512x512/apps"
run install -m 0644 "$PKG_DIR/doc/assets/icon.png" "$DATA_DIR/icons/hicolor/512x512/apps/sofadec.png"
HICOLOR_DIR="$DATA_DIR/icons/hicolor"
if [[ ! -f "$HICOLOR_DIR/index.theme" ]]; then
  if [[ -f /usr/share/icons/hicolor/index.theme ]]; then
    run install -m 0644 /usr/share/icons/hicolor/index.theme "$HICOLOR_DIR/index.theme"
  else
    if [[ "$DRY_RUN" -eq 1 ]]; then
      echo "[dry-run] write $HICOLOR_DIR/index.theme"
    else
      printf '[Icon Theme]\nName=Hicolor\nComment=Fallback icon theme\nDirectories=512x512/apps\n\n[512x512/apps]\nSize=512\nContext=Applications\nType=Fixed\n' > "$HICOLOR_DIR/index.theme"
    fi
  fi
fi
if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[dry-run] refresh icon cache in $HICOLOR_DIR"
elif command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$HICOLOR_DIR" 2>/dev/null || true
fi
if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[dry-run] write $DATA_DIR/applications/sofadec.desktop (Exec=\"$BIN_DIR/sofadec-app\")"
else
  sed "s|^Exec=.*|Exec=\"$BIN_DIR/sofadec-app\"|" \
    "$PKG_DIR/script/sofadec.desktop" > "$DATA_DIR/applications/sofadec.desktop"
  chmod 0644 "$DATA_DIR/applications/sofadec.desktop"
fi

if [[ "$DRY_RUN" -eq 0 ]] && command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DATA_DIR/applications" 2>/dev/null || true
fi

AUTOSTART="$HOME/.config/autostart/sofadec.desktop"
if [[ "$DRY_RUN" -eq 0 && -f "$AUTOSTART" ]] && grep -q '^X-GNOME-Autostart-enabled=true' "$AUTOSTART"; then
  run sed -i "s|^Exec=.*|Exec=\"$BIN_DIR/sofadec-app\" --minimized|" "$AUTOSTART"
  echo "Updated autostart entry: $AUTOSTART"
fi

if [[ -n "$PREFIX" && "$PREFIX" != "${HOME}/.local" && "$EUID" -eq 0 ]]; then
  run install -m 0644 "$PKG_DIR/script/61-sofadeck.rules" /etc/udev/rules.d/61-sofadeck.rules
  run install -m 0644 "$PKG_DIR/script/uinput.conf" /etc/modules-load.d/sofadec-uinput.conf
  run udevadm control --reload-rules || true
fi

echo "Done. Launch SofaDeck from your application menu or run: $BIN_DIR/sofadec-app"
if [[ -z "$PREFIX" ]]; then
  echo "Note: ensure $BIN_DIR is in your PATH to run 'sofadec-app' / 'sofadec' from a terminal."
fi
