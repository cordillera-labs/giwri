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

# The workflow captures several states from one immutable checkout. Its first
# capture performs the production Tauri build, then later captures may reuse
# that exact binary with GIWRI_SCREENSHOT_SKIP_BUILD=1. Standalone invocations
# still build by default, so this optimization cannot silently use a stale app.
if [[ "${GIWRI_SCREENSHOT_SKIP_BUILD:-0}" != "1" ]]; then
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
fi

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

# Connect to the Xvfb server started by the shell wrapper and locate the mapped
# top-level window belonging to the Tauri process.
d = display.Display()
root = d.screen().root


def descendants(window):
    for child in window.query_tree().children:
        yield child
        yield from descendants(child)


def window_pid(window):
    atom = d.intern_atom("_NET_WM_PID")
    prop = window.get_full_property(atom, X.AnyPropertyType)
    if prop is None or not len(prop.value):
        return None
    return int(prop.value[0])


def mapped_geometry(window):
    attrs = window.get_attributes()
    if attrs.map_state != X.IsViewable:
        return None
    geo = window.get_geometry()
    if geo.width < 400 or geo.height < 300:
        return None
    return geo


window = None
for _ in range(80):
    for candidate in descendants(root):
        try:
            if window_pid(candidate) == app_pid and mapped_geometry(candidate):
                window = candidate
                break
        except Exception:
            continue
    if window is not None:
        break
    time.sleep(0.1)

if window is None:
    print("GIWRI window did not map", file=sys.stderr)
    print(app_log.read_text(errors="replace"), file=sys.stderr)
    sys.exit(1)

# Give WebKit a short deterministic paint interval before any navigation.
time.sleep(1.2)


def key(name):
    keysym = XK.string_to_keysym(name)
    keycode = d.keysym_to_keycode(keysym)
    xtest.fake_input(d, X.KeyPress, keycode)
    xtest.fake_input(d, X.KeyRelease, keycode)
    d.sync()
    time.sleep(0.12)


# The first-run screen is the initial focus context. Navigation below uses only
# ordinary keyboard input against the real window. It does not set application
# state through a test API.
if surface == "first-run-subdued":
    key("Tab")
    key("Return")
elif surface == "first-run-deranged":
    key("Tab")
    key("Tab")
    key("Tab")
    key("Return")
elif surface in {"selection", "selection-warning", "viewer", "viewer-inspector", "viewer-static-plan"}:
    # Accept the default Ritual posture, then proceed through the selection
    # surface using its ordinary keyboard controls.
    key("Tab")
    key("Tab")
    key("Return")
    time.sleep(0.35)

    if surface != "selection-warning":
        # Select the tracked Ritual and continue into the Viewer when requested.
        key("Tab")
        key("Tab")
        key("Return")
        time.sleep(0.35)

    if surface in {"viewer", "viewer-inspector", "viewer-static-plan"}:
        key("Tab")
        key("Tab")
        key("Return")
        time.sleep(0.8)

    if surface == "viewer-inspector":
        # Expand the selected-node inspector through its focused control.
        key("Tab")
        key("Return")
        time.sleep(0.5)
    elif surface == "viewer-static-plan":
        # Reach and summon the Static Plan lens through keyboard focus.
        for _ in range(3):
            key("Tab")
        key("Return")
        time.sleep(0.5)

geo = window.get_geometry()
raw = window.get_image(0, 0, geo.width, geo.height, X.ZPixmap, 0xFFFFFFFF)
if raw is None:
    print("X11 returned no image data for the GIWRI window", file=sys.stderr)
    sys.exit(1)

image = Image.frombytes("RGB", (geo.width, geo.height), raw.data, "raw", "BGRX")
out.parent.mkdir(parents=True, exist_ok=True)
image.save(out)

stats = ImageStat.Stat(image)
mean = sum(stats.mean) / 3
stddev = sum(stats.stddev) / 3
colors = image.convert("RGB").getcolors(maxcolors=4096)
color_count = "4096+" if colors is None else str(len(colors))

# Validate that we captured rendered application content rather than an empty or
# nearly-uniform native window. These are deliberately presentation-agnostic
# checks; they do not encode expected workflow state or pixel snapshots.
if mean > 245 or stddev < 3:
    print(
        f"Captured GIWRI window looks unrendered: mean={mean:.2f}, stddev={stddev:.2f}, colors={color_count}",
        file=sys.stderr,
    )
    print(app_log.read_text(errors="replace"), file=sys.stderr)
    sys.exit(1)

print(
    f"Captured {surface} GIWRI window {geo.width}x{geo.height}; mean={mean:.2f}, pixel stddev={stddev:.2f}, colors={color_count}"
)
PY

echo "Captured validated native Tauri ${surface} surface -> $out"
