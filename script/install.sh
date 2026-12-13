#!/usr/bin/env bash
# Install udev rules, uinput module and group membership for SofaDeck on Linux.
# Usage: sudo bash script/install.sh [--dry-run]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DRY_RUN=0

for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=1 ;;
    -h|--help)
      echo "Usage: sudo bash $0 [--dry-run]"
      exit 0
      ;;
    *)
      echo "Unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

TARGET_USER="${SUDO_USER:-}"
if [[ -z "$TARGET_USER" && -n "${PKEXEC_UID:-}" ]]; then
  TARGET_USER="$(id -un "$PKEXEC_UID" 2>/dev/null || true)"
fi
if [[ -z "$TARGET_USER" ]]; then
  TARGET_USER="$(logname 2>/dev/null || echo "${USER:-root}")"
fi
if [[ "$TARGET_USER" == "root" ]]; then
  echo "Error: run with sudo or pkexec from your normal user account so group membership is applied to the right user." >&2
  exit 1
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

echo "Installing SofaDeck Linux permissions for user: $TARGET_USER"

run install -m 0644 "$SCRIPT_DIR/61-sofadeck.rules" /etc/udev/rules.d/61-sofadeck.rules
run rm -f /etc/udev/rules.d/99-sofadeck.rules
run install -m 0644 "$SCRIPT_DIR/uinput.conf" /etc/modules-load.d/sofadec-uinput.conf
run groupadd -f uinput
run usermod -aG uinput,input "$TARGET_USER"
run modprobe uinput
run udevadm control --reload-rules
run udevadm trigger --subsystem-match=input --action=add
run udevadm trigger --subsystem-match=misc --action=add

echo ""
if [[ "$DRY_RUN" -eq 0 ]]; then
  echo "Done. Please log out and log back in for group membership (uinput, input) to take effect."
else
  echo "Dry run finished. Run with sudo without --dry-run to apply."
fi
