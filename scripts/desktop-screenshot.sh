#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

out="${1:-artifacts/giwri-desktop.png}"
target_dir="${GIWRI_SCREENSHOT_TARGET_DIR:-$HOME/.cache/giwri-desktop-screenshot-target}"
binary="$target_dir/release/giwri-desktop"

missing=()
for command in Xvfb uv pnpm; do
    command -v "$command" >/dev/null 2>&1 || missing+=("$command")
done
if ((${#missing[@]} > 0)); then
    printf 'desktop screenshot capture cannot run on this host. Missing: %s\n' "${missing[*]}" >&2
    echo 'Xvfb is a runner prerequisite; uv and pnpm are provisioned by the screenshot workflow.' >&2
    exit 1
fi

mkdir -p "$(dirname "$out")" "$target_dir"

# Build through Tauri's production command rather than invoking Cargo directly.
# A raw Cargo release binary is not sufficient evidence that Tauri has prepared
# and embedded frontendDist with its production build context; in CI that path
# mapped a real native window but left WebKit on a nearly-white error surface.
# `--no-bundle` skips only installer/package construction. The application
# binary is still a release build and the Tauri CLI runs the configured
# beforeBuildCommand/frontendDist pipeline. Keep Cargo output outside the
# checkout so the self-hosted runner can reuse compiled dependencies.
CARGO_TARGET_DIR="$target_dir" CARGO_INCREMENTAL=0 \
    pnpm --filter giwri-desktop tauri build --no-bundle

if [[ ! -x "$binary" ]]; then
    echo "Tauri production build did not produce the expected binary: $binary" >&2
    exit 1
fi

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

# Discover and capture the mapped X11 drawable itself. Capturing the Xvfb root
# framebuffer is not sufficient evidence: on a headless GTK/WebKit session the
# root can remain black even while a child window is mapped and painted.
uv run --quiet \
    --with 'python-xlib==0.33' \
    --with 'pillow==11.3.0' \
    python - "$out" "$app_pid" "$app_log" <<'PY'
import os
import sys
import time
from pathlib import Path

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
        if attrs.map_state == X.IsViewable and geom.width >= 800 and geom.height >= 500:
            return window, geom.width, geom.height
    return None


def capture_window(window, width: int, height: int) -> Image.Image:
    reply = window.get_image(0, 0, width, height, X.ZPixmap, 0xFFFFFFFF)
    if reply is None or not reply.data:
        raise RuntimeError("X11 returned no pixels for the GIWRI window")

    pixel_count = width * height
    bytes_per_pixel, remainder = divmod(len(reply.data), pixel_count)
    if remainder:
        raise RuntimeError(
            f"unexpected X11 image stride: {len(reply.data)} bytes for {width}x{height}"
        )
    if bytes_per_pixel == 4:
        return Image.frombytes("RGB", (width, height), reply.data, "raw", "BGRX")
    if bytes_per_pixel == 3:
        return Image.frombytes("RGB", (width, height), reply.data, "raw", "BGR")
    raise RuntimeError(f"unsupported X11 pixel width: {bytes_per_pixel} bytes")


dpy = display.Display(os.environ["DISPLAY"])
root = dpy.screen().root
found = None
for _ in range(120):
    if not process_alive():
        print("GIWRI desktop exited before its window became visible.", file=sys.stderr)
        if app_log.exists():
            print(app_log.read_text(errors="replace"), file=sys.stderr)
        raise SystemExit(1)
    found = mapped_giwri_window(root)
    if found is not None:
        break
    time.sleep(0.25)

if found is None:
    names = sorted({title(window) for window in walk(root) if title(window)})
    print(f"Timed out waiting for a mapped GIWRI Tauri window; X11 titles={names}", file=sys.stderr)
    if app_log.exists():
        print(app_log.read_text(errors="replace"), file=sys.stderr)
    raise SystemExit(1)

window, width, height = found
image = None
stddev = 0.0
mean = 255.0
unique = 0
colors = None

# Mapping can precede WebKit's first painted frame. Poll the drawable itself
# until it contains real visual variation instead of treating a mapped but
# unpainted surface as a valid screenshot.
for _ in range(60):
    if not process_alive():
        break
    candidate = capture_window(window, width, height)
    stat = ImageStat.Stat(candidate)
    stddev = max(stat.stddev)
    mean = sum(stat.mean) / len(stat.mean)
    colors = candidate.getcolors(maxcolors=4096)
    unique = 4097 if colors is None else len(colors)
    # GIWRI's desktop surfaces are intentionally dark. The brightness bound is
    # deliberately generous, but rejects WebKit's nearly-white connection
    # error page, which otherwise has enough text to pass variance/color tests.
    if stddev >= 2.0 and unique >= 16 and mean < 220.0:
        image = candidate
        break
    time.sleep(0.5)

if image is None:
    print(
        f"Mapped GIWRI window never produced a valid application frame: "
        f"{width}x{height}, mean={mean:.2f}, stddev={stddev:.2f}, colors={unique}",
        file=sys.stderr,
    )
    if app_log.exists():
        print(app_log.read_text(errors="replace"), file=sys.stderr)
    raise SystemExit(1)

image.save(out, format="PNG")
print(
    f"Captured mapped GIWRI window {image.width}x{image.height}; "
    f"mean={mean:.2f}, pixel stddev={stddev:.2f}, "
    f"colors={'4096+' if colors is None else unique}"
)
PY

if [[ ! -s "$out" ]]; then
    echo "Screenshot was not written: $out" >&2
    exit 1
fi

printf 'Captured validated native Tauri window -> %s\n' "$out"
