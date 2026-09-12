#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

out="${1:-artifacts/giwri-desktop.png}"
manifest="apps/giwri-desktop/src-tauri/Cargo.toml"
binary="apps/giwri-desktop/src-tauri/target/debug/giwri-desktop"

missing=()
for command in Xvfb uv; do
    command -v "$command" >/dev/null 2>&1 || missing+=("$command")
done
if ((${#missing[@]} > 0)); then
    printf 'desktop screenshot capture cannot run on this host. Missing: %s\n' "${missing[*]}" >&2
    echo 'Xvfb is a runner prerequisite; uv is provisioned by the screenshot workflow.' >&2
    exit 1
fi

mkdir -p "$(dirname "$out")"

# The ordinary desktop gate has already built the production web frontend.
# Build the thin Tauri binary explicitly so this capture executes the native
# host rather than substituting a browser preview.
cargo +stable build --manifest-path "$manifest" --bin giwri-desktop

runtime_dir="$(mktemp -d)"
chmod 700 "$runtime_dir"
export XDG_RUNTIME_DIR="$runtime_dir"
export DISPLAY=:99
export GDK_BACKEND=x11
export LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_COMPOSITING_MODE=1
export NO_AT_BRIDGE=1

xvfb_log="$(mktemp)"
app_log="$(mktemp)"
Xvfb "$DISPLAY" -screen 0 1280x900x24 -nolisten tcp -ac >"$xvfb_log" 2>&1 &
xvfb_pid=$!
app_pid=''
cleanup() {
    if [[ -n "$app_pid" ]]; then
        kill "$app_pid" >/dev/null 2>&1 || true
        wait "$app_pid" 2>/dev/null || true
    fi
    kill "$xvfb_pid" >/dev/null 2>&1 || true
    wait "$xvfb_pid" 2>/dev/null || true
    rm -rf "$runtime_dir" "$xvfb_log" "$app_log"
}
trap cleanup EXIT

# Xvfb is local and normally ready nearly immediately. Keep the delay bounded
# and then let the Tauri process itself tell us if the display was unusable.
sleep 0.5
if ! kill -0 "$xvfb_pid" >/dev/null 2>&1; then
    echo 'Xvfb exited before the desktop application started.' >&2
    cat "$xvfb_log" >&2
    exit 1
fi

"$binary" >"$app_log" 2>&1 &
app_pid=$!

# WebKit may map the native window before its first painted frame. The isolated
# display contains only GIWRI, so capture the whole 1280x900 Xvfb framebuffer
# after a bounded settle interval rather than depending on a window-manager
# utility that is otherwise irrelevant to the runner.
sleep 5
if ! kill -0 "$app_pid" >/dev/null 2>&1; then
    echo 'GIWRI desktop exited before screenshot capture.' >&2
    cat "$app_log" >&2
    exit 1
fi

uv run --quiet --with 'mss==10.1.0' python - "$out" <<'PY'
import os
import sys
from pathlib import Path

import mss
import mss.tools

out = Path(sys.argv[1])
with mss.mss(display=os.environ["DISPLAY"]) as capture:
    monitor = capture.monitors[0]
    shot = capture.grab(monitor)
    mss.tools.to_png(shot.rgb, shot.size, output=str(out))
PY

if [[ ! -s "$out" ]]; then
    echo "Screenshot was not written: $out" >&2
    exit 1
fi

printf 'Captured native Tauri Xvfb framebuffer -> %s\n' "$out"
