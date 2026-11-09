#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

surface="${GIWRI_SCREENSHOT_SURFACE:-first-run}"
case "${1:-}" in
    --first-run) surface="first-run"; shift ;;
    --first-run-subdued) surface="first-run-subdued"; shift ;;
    --first-run-deranged) surface="first-run-deranged"; shift ;;
    --selection) surface="selection"; shift ;;
    --selection-subdued) surface="selection-subdued"; shift ;;
    --selection-warning) surface="selection-warning"; shift ;;
    --viewer) surface="viewer"; shift ;;
    --viewer-subdued) surface="viewer-subdued"; shift ;;
    --viewer-deranged) surface="viewer-deranged"; shift ;;
    --viewer-inspector) surface="viewer-inspector"; shift ;;
    --viewer-static-plan) surface="viewer-static-plan"; shift ;;
    --viewer-hypillary) surface="viewer-hypillary"; shift ;;
    --*)
        printf "desktop-screenshot.sh: unrecognized option '%s'\n" "$1" >&2
        printf 'usage: scripts/desktop-screenshot.sh [--first-run|--first-run-subdued|--first-run-deranged|--selection|--selection-subdued|--selection-warning|--viewer|--viewer-subdued|--viewer-deranged|--viewer-inspector|--viewer-static-plan|--viewer-hypillary] [output.png]\n' >&2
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
if [[ "${GIWRI_SCREENSHOT_SKIP_BUILD:-0}" != "1" ]]; then
    CARGO_TARGET_DIR="$target_dir" CARGO_INCREMENTAL=0 pnpm --filter giwri-desktop tauri build --no-bundle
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
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$runtime_dir/home"
chmod 700 "$XDG_RUNTIME_DIR" "$runtime_dir/home"
export DISPLAY=:99
export GDK_BACKEND=x11
export LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_COMPOSITING_MODE=1
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export NO_AT_BRIDGE=1

launch_dir="$repo_root"
fixture_dir=''
if [[ "$surface" == "viewer" || "$surface" == "viewer-subdued" || "$surface" == "viewer-deranged" || "$surface" == "viewer-inspector" || "$surface" == "viewer-static-plan" || "$surface" == "viewer-hypillary" || "$surface" == "selection" || "$surface" == "selection-subdued" ]]; then
    fixture_dir="$runtime_dir/viewer-project"
    mkdir -p "$fixture_dir"
    cp "$repo_root/examples/boundary-summons/ritual.toml" "$fixture_dir/ritual.toml"
    cat >"$fixture_dir/giwri.toml" <<'EOF'
giwri_schema = "0.5.1"

[project]
id = "0192b000-0000-7000-8000-00000000000b"
name = "boundary-summons screenshot fixture"

[capture]
include = ["ritual.toml"]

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
    rm -rf "$runtime_dir" "$xvfb_log" "$app_log" 2>/dev/null || true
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
    HOME="$runtime_dir/home" exec "$binary"
) >"$app_log" 2>&1 &
app_pid=$!

uv run --quiet --with 'python-xlib==0.33' --with 'pillow==11.3.0' python - "$out" "$app_pid" "$app_log" "$surface" <<'PY'
import sys
import time
from pathlib import Path
from PIL import Image, ImageChops, ImageStat
from Xlib import X, XK, display
from Xlib.ext import xtest

out = Path(sys.argv[1])
app_pid = int(sys.argv[2])
app_log = Path(sys.argv[3])
surface = sys.argv[4]
d = display.Display()
root = d.screen().root

def descendants(window):
    for child in window.query_tree().children:
        yield child
        yield from descendants(child)

def window_pid(window):
    atom = d.intern_atom("_NET_WM_PID")
    prop = window.get_full_property(atom, X.AnyPropertyType)
    if prop is None or not len(prop.value): return None
    return int(prop.value[0])

def mapped_geometry(window):
    attrs = window.get_attributes()
    if attrs.map_state != X.IsViewable: return None
    geo = window.get_geometry()
    if geo.width < 400 or geo.height < 300: return None
    return geo

window = None
# Poll for the window; 60s is a ceiling for a slow host, not an expected time.
window_deadline = time.monotonic() + 60.0
while time.monotonic() < window_deadline:
    for candidate in descendants(root):
        try:
            if window_pid(candidate) == app_pid and mapped_geometry(candidate):
                window = candidate
                break
        except Exception:
            continue
    if window is not None: break
    time.sleep(0.1)
if window is None:
    print("GIWRI window did not map", file=sys.stderr)
    print(app_log.read_text(errors="replace"), file=sys.stderr)
    sys.exit(1)

def capture_window():
    geo = window.get_geometry()
    raw = window.get_image(0, 0, geo.width, geo.height, X.ZPixmap, 0xFFFFFFFF)
    if raw is None: raise RuntimeError("X11 returned no image data for the GIWRI window")
    return geo, Image.frombytes("RGB", (geo.width, geo.height), raw.data, "raw", "BGRX")

def frame_metrics(image):
    stats = ImageStat.Stat(image)
    mean = sum(stats.mean) / 3
    stddev = sum(stats.stddev) / 3
    colors = image.convert("RGB").getcolors(maxcolors=4096)
    return mean, stddev, "4096+" if colors is None else str(len(colors))

def painted_frame(image):
    mean, stddev, _ = frame_metrics(image)
    return mean <= 245 and stddev >= 3

def viewer_graph_frame(image):
    width, height = image.size
    gray = image.convert("L")
    node_band = gray.crop((50, 300, min(1050, width), min(470, height)))
    projection_anchor = gray.crop((760, 10, min(1090, width), min(180, height)))
    return sum(node_band.histogram()[71:]) >= 4000 and sum(projection_anchor.histogram()[71:]) >= 500

def materialized_lens_frame(reference, image):
    width, height = image.size
    # Static Plan is now a summoned Ward registered to the right-side
    # instrument rail rather than a lower-left dashboard card.
    box = (max(560, width - 520), max(300, height - 440), width - 70, height - 60)
    histogram = ImageChops.difference(reference.crop(box).convert("L"), image.crop(box).convert("L")).histogram()
    return sum(histogram[6:]) >= 1800

def changed_pixels(reference, image, box, threshold=6):
    histogram = ImageChops.difference(reference.crop(box).convert("L"), image.crop(box).convert("L")).histogram()
    return sum(histogram[threshold:])

def rank_handoff_frame(reference, image):
    width, height = image.size
    projection_box = (760, 10, min(1090, width), min(180, height))
    graph_box = (50, 180, min(1050, width), min(520, height))
    return changed_pixels(reference, image, projection_box) >= 250 and changed_pixels(reference, image, graph_box) >= 2400

# Every wait below is on visible state. A timeout is only a ceiling that turns
# a hang into a failure; nothing waits for a fixed time and assumes the app has
# caught up. Hosts differ widely in render speed (a software-rendered runner
# can take seconds per frame), so ceilings are generous and every wait logs how
# long it took, which is what a failure on a slow runner needs to show.
STATE_CEILING = 30.0

def wait_for_frame(predicate, description, timeout=STATE_CEILING, fatal=True):
    started = time.monotonic()
    deadline = started + timeout
    last_geo = last_image = None
    while time.monotonic() < deadline:
        try: last_geo, last_image = capture_window()
        except RuntimeError:
            time.sleep(0.2); continue
        if predicate(last_image):
            print(f"state reached after {time.monotonic() - started:.2f}s: {description}", file=sys.stderr)
            return last_geo, last_image
        time.sleep(0.2)
    if not fatal:
        print(f"state not reached within {timeout:.0f}s, retrying: {description}", file=sys.stderr)
        return None
    if last_image is not None:
        out.parent.mkdir(parents=True, exist_ok=True); last_image.save(out)
        mean, stddev, color_count = frame_metrics(last_image)
        print(f"Timed out waiting for {description}: mean={mean:.2f}, stddev={stddev:.2f}, colors={color_count}", file=sys.stderr)
    else: print(f"Timed out waiting for {description}; no frame was readable", file=sys.stderr)
    print(app_log.read_text(errors="replace"), file=sys.stderr); sys.exit(1)

def click(x, y, settle=0.35):
    window.warp_pointer(int(round(x)), int(round(y))); d.sync()
    xtest.fake_input(d, X.ButtonPress, 1); xtest.fake_input(d, X.ButtonRelease, 1)
    # Park the pointer off any control straight away: a pointer left resting
    # on a control with a title shows a native tooltip window, which the
    # capture would include as an opaque box.
    window.warp_pointer(2, 2); d.sync(); time.sleep(settle)

def press_key(name, settle=0.12):
    keycode = d.keysym_to_keycode(XK.string_to_keysym(name))
    if keycode == 0: raise RuntimeError(f"X11 could not resolve key {name}")
    xtest.fake_input(d, X.KeyPress, keycode); xtest.fake_input(d, X.KeyRelease, keycode); d.sync(); time.sleep(settle)

def act_until(action, predicate, description, attempts=3, ceiling=10.0):
    """Repeat an idempotent action until its visible result appears.

    An input that arrives while a slow host is still rendering can be lost;
    re-sending an idempotent one (choosing the same row, clicking the same
    node) is safe, and is what a person would do.
    """
    for attempt in range(1, attempts + 1):
        action()
        result = wait_for_frame(predicate, f"{description} (attempt {attempt})", ceiling, fatal=attempt == attempts)
        if result is not None: return result

def specimen_readout_box(geo):
    """The first-run specimen's profile readout, which names the active profile."""
    return (int(geo.width * 0.62), int(geo.height * 0.5), int(geo.width * 0.86), int(geo.height * 0.77))

def selection_catalog_box(geo):
    """The tracked-Ritual catalog that only the selection surface draws."""
    return (int(geo.width * 0.54), 300, geo.width - 42, 512)

def viewer_entry_box(geo):
    """The Viewer entry control, which lights when a tracked Ritual is chosen."""
    return (int(geo.width * 0.54), geo.height - 82, geo.width - 42, geo.height - 30)

def rail_slot_band(geo):
    """The instrument rail's ward slot (components/rail.css: rail 320px wide,
    12px from the right; slot between the Field Camera and the seals)."""
    return (geo.width - 310, 240, geo.width - 22, geo.height - 120)

def ritual_field_geometry(geo):
    """Return the current native Ritual field box in window coordinates."""
    left = 28
    top = 80
    right_inset = 40 if geo.width <= 1180 else 34
    bottom_inset = 52 if geo.width <= 1180 else 50
    return left, top, geo.width - right_inset, geo.height - bottom_inset

def ritual_world_to_window(geo, world_x, world_y, world_width=960, world_height=560):
    """Project initial-fit Ritual coordinates through the rendered SVG viewport.

    Keep this in lock-step with ritual-operational-art-direction.css. The
    witness deliberately derives node placement from the presentation contract
    rather than accumulating fixed screen coordinates as the workstation moves.
    """
    field_left, field_top, field_right, field_bottom = ritual_field_geometry(geo)
    field_width = field_right - field_left
    field_height = field_bottom - field_top
    scale = min(field_width / world_width, field_height / world_height)
    rendered_width = world_width * scale
    rendered_height = world_height * scale
    origin_x = field_left + (field_width - rendered_width) / 2
    origin_y = field_top + (field_height - rendered_height) / 2
    return origin_x + world_x * scale, origin_y + world_y * scale


def selection_resolution_points(geo):
    """Return authored-binding and Viewer-terminus points for the resolution machine.

    Keep this in lock-step with selection-surface-art-direction.css. The
    selection surface is deliberately asymmetric now, so the old centered
    startup coordinates are no longer valid screenshot controls.
    """
    chamber_left = geo.width * (0.54 if geo.width <= 1120 else 0.55)
    chamber_right = geo.width - (42 if geo.width <= 1120 else 58)
    chamber_center = (chamber_left + chamber_right) / 2
    # The first tracked binding follows the heading and PROJECT readout in the
    # chamber that begins at y=302. Its 50px row is centered around ~400px.
    catalog_y = 400
    # The Viewer terminus is fixed 30px from the lower edge and is ~38px high.
    enter_y = geo.height - 49
    return chamber_center, catalog_y, chamber_center, enter_y

wait_for_frame(painted_frame, "initial GIWRI application paint")
# First-run profile selection deliberately uses the accessible control order
# rather than screen coordinates. The calibration machine is allowed to change
# silhouette and move its detent rail between presentation profiles without
# making the native screenshot witness depend on those presentation details.
# The first three focusable controls are Subdued, Ritual, Deranged; Continue is
# fourth. Selecting a profile leaves focus on that detent.
RITUAL_INDEX = 2  # the default profile; selecting it changes nothing visible

def select_presentation_profile(index, continue_into_app=False, await_selection=True):
    geo, before = capture_window()
    for _ in range(index):
        press_key("Tab")
    press_key("Return")
    if index != RITUAL_INDEX:
        box = specimen_readout_box(geo)
        wait_for_frame(lambda image: changed_pixels(before, image, box) >= 1200, f"presentation profile {index} applied to the specimen readout")
    if not continue_into_app:
        return
    _, calibrated = capture_window()
    for _ in range(4 - index):
        press_key("Tab")
    press_key("Return")
    if await_selection:
        box = selection_catalog_box(geo)
        wait_for_frame(lambda image: changed_pixels(calibrated, image, box) >= 3000, "Project / Ritual selection surface")

if surface == "first-run-subdued":
    select_presentation_profile(1)
elif surface == "first-run-deranged":
    select_presentation_profile(3)
elif surface in {"selection","selection-subdued","selection-warning","viewer","viewer-subdued","viewer-deranged","viewer-inspector","viewer-static-plan","viewer-hypillary"}:
    profile_index = 1 if surface in {"selection-subdued","viewer-subdued"} else 3 if surface == "viewer-deranged" else 2
    # The warning witness must see the resolution instrument before it
    # settles, so it does not wait for the settled selection surface.
    select_presentation_profile(
        profile_index,
        continue_into_app=True,
        await_selection=surface != "selection-warning",
    )
    if surface == "selection-warning":
        _, resolving_project = capture_window(); warning_box=(190,309,910,391)
        wait_for_frame(lambda image: changed_pixels(resolving_project,image,warning_box)>=250,"settled project-resolution warning instrument")
    if surface in {"selection","selection-subdued","viewer","viewer-subdued","viewer-deranged","viewer-inspector","viewer-static-plan","viewer-hypillary"}:
        selection_geo, unchosen = capture_window()
        catalog_x, catalog_y, enter_x, enter_y = selection_resolution_points(selection_geo)
        entry_box = viewer_entry_box(selection_geo)
        act_until(
            lambda: click(catalog_x, catalog_y),
            lambda image: changed_pixels(unchosen, image, entry_box) >= 400,
            "tracked Ritual chosen and Viewer entry ready",
            attempts=4,
        )
    if surface in {"viewer","viewer-subdued","viewer-deranged","viewer-inspector","viewer-static-plan","viewer-hypillary"}:
        click(enter_x, enter_y); wait_for_frame(viewer_graph_frame,"canonical Ritual graph")
    if surface == "viewer-inspector":
        # boundary-summons has four single-node ranks. layoutRitualDefinition
        # therefore places publish-report at world (840, 280) in the initial
        # 960x560 graph. Project that authored geometry through the actual
        # native window instead of guessing a fixed screen pixel.
        graph_geo, compact_baseline = capture_window()
        node_x, node_y = ritual_world_to_window(graph_geo, 840, 280)
        _, selected_right_edge = act_until(
            lambda: click(node_x, node_y),
            lambda image: changed_pixels(compact_baseline,image,(600,120,min(1095,graph_geo.width),520))>=600,
            "selected right-edge Viewer node and compact inspector")
        # publish-report is the last focusable graph node. Pointer selection
        # focuses that authored node, so ordinary Tab order enters the inspector
        # at PIN and then DEEPEN. This exercises the real accessible control
        # sequence without guessing button coordinates from a visual layout.
        # Pinning moves inspection into the instrument rail's ward slot, and
        # keeps keyboard focus on PIN; deepening then grows the Ward upward
        # in the same slot. Both are witnessed in that slot.
        ward_band = rail_slot_band(graph_geo)
        press_key("Tab")
        press_key("Return")
        _, pinned_inspector = wait_for_frame(
            lambda image: changed_pixels(selected_right_edge, image, ward_band) >= 450,
            "pinned Viewer inspector in the rail's ward slot",
        )
        press_key("Tab")
        press_key("Return")
        wait_for_frame(
            lambda image: changed_pixels(pinned_inspector, image, ward_band) >= 650,
            "expanded pinned Viewer inspector",
        )
    elif surface == "viewer-static-plan":
        static_geo, static_plan_baseline = capture_window()
        # The rail's seals are a fixed grid (components/rail.css): Static Plan
        # and Key share the bottom row, Key at the right edge (12px inset).
        static_plan_seal=(static_geo.width-141, static_geo.height-33)
        _, materialized_plan = act_until(
            lambda: click(*static_plan_seal),
            lambda image: materialized_lens_frame(static_plan_baseline,image),
            "summoned Static Plan lens",
            attempts=2,
        )
        # Summoning a lens from its focused seal moves focus to the lens's
        # first control (DISMISS); the next control is the R0 rank.
        press_key("Tab")
        press_key("Return")
        wait_for_frame(lambda image: rank_handoff_frame(materialized_plan,image),"Static Plan rank handoff into Schema")
    elif surface == "viewer-hypillary":
        hypillary_geo, hypillary_baseline = capture_window()
        # The Hypillary seal takes the top row of the rail's seal grid, right-
        # aligned; the open instrument stands left of the rail.
        hypillary_seal=(hypillary_geo.width-90, hypillary_geo.height-85)
        hypillary_box=(
            max(120,hypillary_geo.width-954),
            max(230,hypillary_geo.height-500),
            hypillary_geo.width-350,
            hypillary_geo.height-62,
        )
        _, summoned_hypillary = act_until(
            lambda: click(*hypillary_seal),
            lambda image: changed_pixels(hypillary_baseline,image,hypillary_box)>=5500,
            "summoned live Hypillary instrument",
            attempts=2,
        )
        # A live instrument must continue changing after materialization. This
        # witnesses the Canvas render loop separately from the static housing.
        wait_for_frame(
            lambda image: changed_pixels(summoned_hypillary,image,hypillary_box)>=500,
            "live Hypillary telemetry geometry",
        )
try: geo,image=capture_window()
except RuntimeError as cause: print(str(cause),file=sys.stderr); sys.exit(1)
out.parent.mkdir(parents=True,exist_ok=True); image.save(out)
mean,stddev,color_count=frame_metrics(image)
if mean>245 or stddev<3:
    print(f"Captured GIWRI window looks unrendered: mean={mean:.2f}, stddev={stddev:.2f}, colors={color_count}",file=sys.stderr)
    print(app_log.read_text(errors="replace"),file=sys.stderr); sys.exit(1)
print(f"Captured {surface} GIWRI window {geo.width}x{geo.height}; mean={mean:.2f}, pixel stddev={stddev:.2f}, colors={color_count}")
PY

echo "Captured validated native Tauri ${surface} surface -> $out"
