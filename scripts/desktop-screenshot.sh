#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

surface="${GIWRI_SCREENSHOT_SURFACE:-first-run}"
case "${1:-}" in
    --first-run)
        surface="first-run"
        shift
        ;;
    --first-run-subdued)
        surface="first-run-subdued"
        shift
        ;;
    --first-run-deranged)
        surface="first-run-deranged"
        shift
        ;;
    --selection)
        surface="selection"
        shift
        ;;
    --selection-warning)
        surface="selection-warning"
        shift
        ;;
    --viewer)
        surface="viewer"
        shift
        ;;
    --viewer-inspector)
        surface="viewer-inspector"
        shift
        ;;
    --viewer-static-plan)
        surface="viewer-static-plan"
        shift
        ;;
    --*)
        printf "desktop-screenshot.sh: unrecognized option '%s'\n" "$1" >&2
        printf 'usage: scripts/desktop-screenshot.sh [--first-run|--first-run-subdued|--first-run-deranged|--selection|--selection-warning|--viewer|--viewer-inspector|--viewer-static-plan] [output.png]\n' >&2
        exit 2
        ;;
esac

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
export XDG_RUNTIME_DIR="$runtime_dir/runtime"
export XDG_DATA_HOME="$runtime_dir/data"
export XDG_CONFIG_HOME="$runtime_dir/config"
export XDG_CACHE_HOME="$runtime_dir/cache"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
chmod 700 "$XDG_RUNTIME_DIR"
export DISPLAY=:99
export GDK_BACKEND=x11
export LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_COMPOSITING_MODE=1
export NO_AT_BRIDGE=1

launch_dir="$repo_root"
fixture_dir=''
if [[ "$surface" == "viewer" || "$surface" == "viewer-inspector" || "$surface" == "viewer-static-plan" || "$surface" == "selection" ]]; then
    # Exercise the real host bridge against a real checked-in Ritual document,
    # while making its project binding explicit in an ephemeral CI-only
    # manifest. The Grimoire identity is syntactically valid authored fixture
    # metadata; no history or execution facts are fabricated or displayed.
    fixture_dir="$runtime_dir/viewer-project"
    mkdir -p "$fixture_dir"
    cp "$repo_root/examples/boundary-summons/ritual.toml" "$fixture_dir/ritual.toml"
    cat >"$fixture_dir/giwri.toml" <<'EOF'
giwri_schema = "0.4.0"

[project]
id = "0192b000-0000-7000-8000-00000000000b"
name = "boundary-summons screenshot fixture"

[ritual.viewer]
path = "ritual.toml"
grimoire = "grimoire:0192b000-0000-7000-8000-00000000000c"
EOF
    launch_dir="$fixture_dir"
fi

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

(
    cd "$launch_dir"
    exec "$binary"
) >"$app_log" 2>&1 &
app_pid=$!

# Discover and capture the mapped X11 drawable itself. Capturing the Xvfb root
# framebuffer is not sufficient evidence: on a headless GTK/WebKit session the
# root can remain black even while a child window is mapped and painted.
# Selection/viewer modes use the same X11 session and ordinary keyboard path.
# Production application code receives no screenshot-only route or state.
uv run --quiet \
    --with 'python-xlib==0.33' \
    --with 'pillow==11.3.0' \
    python - "$out" "$app_pid" "$app_log" "$surface" <<'PY'
import os
import sys
import time
from pathlib import Path

from PIL import Image, ImageStat
from Xlib import X, XK, display
from Xlib.ext import xtest

out = Path(sys.argv[1])
app_pid = int(sys.argv[2])
app_log = Path(sys.argv[3])
surface = sys.argv[4]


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


def valid_frame(window, width: int, height: int):
    image = capture_window(window, width, height)
    stat = ImageStat.Stat(image)
    stddev = max(stat.stddev)
    mean = sum(stat.mean) / len(stat.mean)
    colors = image.getcolors(maxcolors=4096)
    unique = 4097 if colors is None else len(colors)
    valid = stddev >= 2.0 and unique >= 16 and mean < 220.0
    return valid, image, mean, stddev, unique, colors


def wait_for_frame(window, width: int, height: int, attempts: int = 60):
    last = None
    for _ in range(attempts):
        if not process_alive():
            break
        last = valid_frame(window, width, height)
        if last[0]:
            return last
        time.sleep(0.5)
    return last


def press_key(dpy, name: str, *, shift: bool = False):
    keysym = XK.string_to_keysym(name)
    keycode = dpy.keysym_to_keycode(keysym)
    if not keycode:
        raise RuntimeError(f"X11 has no keycode for {name}")
    shift_code = dpy.keysym_to_keycode(XK.string_to_keysym("Shift_L"))
    if shift:
        xtest.fake_input(dpy, X.KeyPress, shift_code)
    xtest.fake_input(dpy, X.KeyPress, keycode)
    xtest.fake_input(dpy, X.KeyRelease, keycode)
    if shift:
        xtest.fake_input(dpy, X.KeyRelease, shift_code)
    dpy.sync()
    time.sleep(0.12)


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
initial = wait_for_frame(window, width, height)
if initial is None or not initial[0]:
    mean = 255.0 if initial is None else initial[2]
    stddev = 0.0 if initial is None else initial[3]
    unique = 0 if initial is None else initial[4]
    print(
        f"Mapped GIWRI window never produced a valid application frame: "
        f"{width}x{height}, mean={mean:.2f}, stddev={stddev:.2f}, colors={unique}",
        file=sys.stderr,
    )
    if app_log.exists():
        print(app_log.read_text(errors="replace"), file=sys.stderr)
    raise SystemExit(1)

if surface == "first-run-subdued":
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    dpy.sync()

    # First-run selector focus order is Subdued, Ritual, Deranged, Continue.
    # Select Subdued through the real UI and leave the selector mounted so the
    # capture validates the lore-free/restrained appearance preview itself.
    press_key(dpy, "Tab")
    press_key(dpy, "Return")
    time.sleep(0.8)
elif surface == "first-run-deranged":
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    dpy.sync()

    # First-run selector focus order is Subdued, Ritual, Deranged, Continue.
    # Select Deranged through the real UI and leave the selector mounted so the
    # capture validates the GPU-backed appearance preview itself.
    for _ in range(3):
        press_key(dpy, "Tab")
    press_key(dpy, "Return")
    time.sleep(1.5)
elif surface in (
    "selection",
    "selection-warning",
    "viewer",
    "viewer-inspector",
    "viewer-static-plan",
):
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    dpy.sync()

    # First-run selector: Subdued, Ritual, Deranged, Continue. Keep the default
    # Ritual posture and activate Continue through ordinary keyboard focus.
    for _ in range(4):
        press_key(dpy, "Tab")
    press_key(dpy, "Return")
    time.sleep(1.5)

if surface in ("viewer", "viewer-inspector", "viewer-static-plan"):
    # Project/Ritual selection now has no fake navigation rail. The one tracked
    # `viewer` Ritual is therefore the first focusable control on this surface;
    # selecting it enables ENTER RITUAL VIEWER immediately before it in DOM
    # order, so Shift+Tab reaches that action without relying on pixel coords.
    press_key(dpy, "Tab")
    press_key(dpy, "Return")
    time.sleep(0.5)
    press_key(dpy, "Tab", shift=True)
    press_key(dpy, "Return")
    time.sleep(2.0)

if surface == "viewer-inspector":
    # Once the real static Viewer is mounted, focus starts outside the new
    # surface. Its enabled focus order is Back, Structure, Schema, four authored
    # Summon nodes from the checked-in boundary-summons fixture, then INSPECT.
    # Drive that ordinary keyboard path so the capture proves the actual
    # expanded inspector posture without a screenshot-only application hook.
    for _ in range(8):
        press_key(dpy, "Tab")
    press_key(dpy, "Return")
    time.sleep(0.8)

if surface == "viewer-static-plan":
    # Continue through the ordinary Viewer focus order to the latent Static Plan
    # control: Back, Structure, Schema, four authored Summon nodes, INSPECT,
    # three camera controls, KEY, then STATIC PLAN. This validates the summoned
    # analytical posture without adding a screenshot-only route or fake state.
    for _ in range(13):
        press_key(dpy, "Tab")
    press_key(dpy, "Return")
    time.sleep(0.8)

final = wait_for_frame(window, width, height)
if final is None or not final[0]:
    print("GIWRI window did not produce a valid final screenshot frame.", file=sys.stderr)
    if app_log.exists():
        print(app_log.read_text(errors="replace"), file=sys.stderr)
    raise SystemExit(1)

_, image, mean, stddev, unique, colors = final
image.save(out, format="PNG")
print(
    f"Captured {surface} GIWRI window {image.width}x{image.height}; "
    f"mean={mean:.2f}, pixel stddev={stddev:.2f}, "
    f"colors={'4096+' if colors is None else unique}"
)
PY

if [[ ! -s "$out" ]]; then
    echo "Screenshot was not written: $out" >&2
    exit 1
fi

printf 'Captured validated native Tauri %s surface -> %s\n' "$surface" "$out"
