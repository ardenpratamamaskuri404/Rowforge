#!/usr/bin/env sh
# Offline OS-level no-network sandbox wrapper for Rowforge (Linux & macOS).
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
STRICT=0
if [ "${1:-}" = "--strict" ]; then
  STRICT=1
  shift
fi

if [ "$#" -eq 0 ]; then
  set -- rowforge --help
fi

OS_NAME=$(uname -s 2>/dev/null || echo unknown)

case "$OS_NAME" in
  Linux)
    if command -v bwrap >/dev/null 2>&1; then
      exec bwrap --unshare-net --die-with-parent --dev-bind / / "$@"
    elif command -v unshare >/dev/null 2>&1; then
      exec unshare --user --net "$@"
    fi
    ;;
  Darwin)
    if command -v sandbox-exec >/dev/null 2>&1; then
      exec sandbox-exec -f "$SCRIPT_DIR/rowforge.sb" "$@"
    fi
    ;;
esac

if [ "$STRICT" -eq 1 ]; then
  echo "error: no supported OS network sandbox binary (bwrap, unshare, or sandbox-exec) found" >&2
  exit 1
fi

echo "warning: running without OS network namespace wrapper; Rowforge core enforces zero-network at binary level" >&2
exec "$@"
