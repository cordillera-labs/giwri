#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

out="${1:-artifacts/giwri-desktop.png}"
manifest="apps/giwri-desktop/src-tauri/Cargo.toml"
binary="apps/giwri-desktop/src-tauri/target/debug/giwri-desktop"

missing=()
for command in Xvfb xdotool import; do
    command -v "$command" >/dev/null 2>&1 || missing+=("$command")
done
if ((${#missing[@]} > 0)); then
    printf 'desktop screenshot capture cannot run on this host. Missing: %s\n' "${missing[*]}" >&2
    echo 'On Ubuntu: sudo apt install xvfb xdotool imagemagick' >&2
    echo 'Provision these on the self-hosted runner; CI does not mutate the host with sudo.' >&2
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

# Give Xvfb a bounded moment to become ready before starting GTK/WebKit.
for _ in $(seq 1 50); do
    if xdpyinfo -display "$DISPLAY" >/dev/null 2>&1; then
        break
    fi
    sleep 0.1
done
if ! xdpyinfo -display "$DISPLAY" >/dev/null 2>&1; then
    echo 'Xvfb did not become ready.' >&2
    cat "$xvfb_log" >&2
    exit 1
fi

"$binary" >"$app_log" 2>&1 &
app_pid=$!

window_id=''
for _ in $(seq 1 60); do
    if ! kill -0 "$app_pid" >/dev/null 2>&1; then
        echo 'GIWRI desktop exited before its window became visible.' >&2
        cat "$app_log" >&2
        exit 1
    fi
    window_id="$(xdotool search --onlyvisible --name '^GIWRI$' 2>/dev/null | head -n 1 || true)"
    [[ -n "$window_id" ]] && break
    sleep 0.5
done

if [[ -z "$window_id" ]]; then
    echo 'Timed out waiting for the GIWRI Tauri window.' >&2
    cat "$app_log" >&2
    exit 1
fi

# WebKit may map the native window before its first painted frame. A short,
# fixed settle interval avoids capturing the transient blank surface while
# keeping the overall wait bounded.
sleep 2
import -display "$DISPLAY" -window "$window_id" "$out"

if [[ ! -s "$out" ]]; then
    echo "Screenshot was not written: $out" >&2
    exit 1
fi

printf 'Captured native Tauri window %s -> %s\n' "$window_id" "$out"
