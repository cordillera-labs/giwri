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

sleep 0.5
if ! kill -0 "$xvfb_pid" >/dev/null 2>&1; then
    echo 'Xvfb exited before the desktop application started.' >&2
    cat "$xvfb_log" >&2
    exit 1
fi

"$binary" >"$app_log" 2>&1 &
app_pid=$!

# Discover the real mapped Tauri window through X11 rather than assuming that a
# live process has painted something useful. python-xlib keeps this capture
# self-contained without adding screenshot-only packages to the runner.
uv run --quiet \
    --with 'mss==10.1.0' \
    --with 'python-xlib==0.33' \
    --with 'pillow==11.3.0' \
    python - "$out" "$app_pid" "$app_log" <<'PY'
import os
import signal
import statistics
import sys
import time
from pathlib import Path

import mss
import mss.tools
from PIL import Image, ImageStat
from Xlib import X, display

out = Path(sys.argv[1])
app_pid = int(sys.argv[2])
app_log = Path(sys.argv[3])


def process_alive() -> bool:
    try:
        os.kill(app_pid, 0)
    except ProcessLookupError:
        return False
    return True


def title(window) -> str:
    try:
        return window.get_wm_name() or ""
    except Exception:
        return ""


def walk(window):
    yield window
    try:
        children = window.query_tree().children
    except Exception:
        return
    for child in children:
        yield from walk(child)


def mapped_giwri_window(root):
    for window in walk(root):
        if title(window) != "GIWRI":
            continue
        try:
            attrs = window.get_attributes()
            geom = window.get_geometry()
        except Exception:
            continue
        if attrs.map_state != X.IsViewable or geom.width < 100 or geom.height < 100:
            continue
        translated = window.translate_coords(root, 0, 0)
        return {
            "left": translated.x,
            "top": translated.y,
            "width": geom.width,
            "height": geom.height,
        }
    return None


dpy = display.Display(os.environ["DISPLAY"])
root = dpy.screen().root
region = None
for _ in range(120):
    if not process_alive():
        print("GIWRI desktop exited before its window became visible.", file=sys.stderr)
        if app_log.exists():
            print(app_log.read_text(errors="replace"), file=sys.stderr)
        raise SystemExit(1)
    region = mapped_giwri_window(root)
    if region is not None:
        break
    time.sleep(0.25)

if region is None:
    print("Timed out waiting for a mapped GIWRI Tauri window.", file=sys.stderr)
    if app_log.exists():
        print(app_log.read_text(errors="replace"), file=sys.stderr)
    raise SystemExit(1)

# Mapping can precede WebKit's first painted frame. Give the mapped window one
# bounded settle interval, then capture only that native window rectangle.
time.sleep(2)
with mss.mss(display=os.environ["DISPLAY"]) as capture:
    shot = capture.grab(region)
    mss.tools.to_png(shot.rgb, shot.size, output=str(out))

image = Image.open(out).convert("RGB")
stat = ImageStat.Stat(image)
stddev = max(stat.stddev)
colors = image.getcolors(maxcolors=4096)
unique = 4097 if colors is None else len(colors)

# A valid GIWRI surface is a dark interface, so average brightness is not a
# useful witness. Pixel variation is: an all-black/unpainted framebuffer has
# effectively zero variance and one color. Keep the threshold deliberately low
# enough not to encode visual style as a CI semantic.
if image.width < 800 or image.height < 500 or stddev < 2.0 or unique < 16:
    print(
        f"Captured image does not look like a painted GIWRI window: "
        f"{image.width}x{image.height}, stddev={stddev:.2f}, colors={unique}",
        file=sys.stderr,
    )
    raise SystemExit(1)

print(
    f"Captured mapped GIWRI window {image.width}x{image.height}; "
    f"pixel stddev={stddev:.2f}, colors={'4096+' if colors is None else unique}"
)
PY

if [[ ! -s "$out" ]]; then
    echo "Screenshot was not written: $out" >&2
    exit 1
fi

printf 'Captured validated native Tauri window -> %s\n' "$out"
