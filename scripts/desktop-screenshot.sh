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
    --selection-subdued)
        surface="selection-subdued"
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
    --viewer-subdued)
        surface="viewer-subdued"
        shift
        ;;
    --viewer-deranged)
        surface="viewer-deranged"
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
        printf 'usage: scripts/desktop-screenshot.sh [--first-run|--first-run-subdued|--first-run-deranged|--selection|--selection-subdued|--selection-warning|--viewer|--viewer-subdued|--viewer-deranged|--viewer-inspector|--viewer-static-plan] [output.png]\n' >&2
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
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$runtime_dir/home"
chmod 700 "$XDG_RUNTIME_DIR" "$runtime_dir/home"
export DISPLAY=:99
export GDK_BACKEND=x11
export LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_COMPOSITING_MODE=1
# WebKitGTK's default DMA-BUF renderer can still try to open a DRM card even
# when Mesa software rendering and accelerated compositing are disabled. Native
# screenshot CI deliberately runs through Xvfb, so force WebKit's shared-memory
# path as well; this keeps capture independent of self-hosted runner GPU ACLs.
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export NO_AT_BRIDGE=1

launch_dir="$repo_root"
fixture_dir=''
if [[ "$surface" == "viewer" || "$surface" == "viewer-subdued" || "$surface" == "viewer-deranged" || "$surface" == "viewer-inspector" || "$surface" == "viewer-static-plan" || "$surface" == "selection" || "$surface" == "selection-subdued" ]]; then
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
    # WebKit/DBus may briefly recreate XDG_RUNTIME_DIR children (notably
    # runtime/doc) while its helper processes are shutting down. Cleanup is
    # best-effort and must never turn an already validated screenshot red.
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
    # WebKit can retain localStorage beneath HOME independently of XDG paths.
    # Give every requested surface an isolated home so each capture starts from
    # the same first-run state instead of depending on earlier captures.
    HOME="$runtime_dir/home" exec "$binary"
) >"$app_log" 2>&1 &
app_pid=$!

# Discover and capture the mapped X11 drawable itself. Capturing the Xvfb root
# framebuffer is not sufficient evidence: on a headless GTK/WebKit session the
# root can remain black even while a child window is mapped and painted.
# Surface navigation uses ordinary pointer activation of the real controls;
# production application code receives no screenshot-only route or state.
uv run --quiet \
    --with 'python-xlib==0.33' \
    --with 'pillow==11.3.0' \
    python - "$out" "$app_pid" "$app_log" "$surface" <<'PY'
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


def capture_window():
    geo = window.get_geometry()
    raw = window.get_image(0, 0, geo.width, geo.height, X.ZPixmap, 0xFFFFFFFF)
    if raw is None:
        raise RuntimeError("X11 returned no image data for the GIWRI window")
    image = Image.frombytes("RGB", (geo.width, geo.height), raw.data, "raw", "BGRX")
    return geo, image


def frame_metrics(image):
    stats = ImageStat.Stat(image)
    mean = sum(stats.mean) / 3
    stddev = sum(stats.stddev) / 3
    colors = image.convert("RGB").getcolors(maxcolors=4096)
    color_count = "4096+" if colors is None else str(len(colors))
    return mean, stddev, color_count


def painted_frame(image):
    mean, stddev, _ = frame_metrics(image)
    return mean <= 245 and stddev >= 3


def viewer_graph_frame(image):
    # The current Viewer composition has two stable visual invariants that the
    # selection and loading projections do not share: the Projection/Field
    # Camera instrument occupies the upper-right anchor, and authored node
    # plates/conduits occupy the central graph band. Requiring both prevents a
    # visually dense selection screen from being mistaken for a ready Viewer.
    # These are rendering-witness checks only; the host remains authoritative
    # for every graph fact and production code receives no screenshot state.
    width, height = image.size
    gray = image.convert("L")
    node_band = gray.crop((50, 300, min(1050, width), min(470, height)))
    projection_anchor = gray.crop((760, 10, min(1090, width), min(180, height)))
    node_histogram = node_band.histogram()
    anchor_histogram = projection_anchor.histogram()
    node_bright_pixels = sum(node_histogram[71:])
    anchor_bright_pixels = sum(anchor_histogram[71:])
    return node_bright_pixels >= 4000 and anchor_bright_pixels >= 500


def materialized_lens_frame(reference, image):
    # A summoned Static Plan lens occupies the lower-left/center instrument
    # plane above its seal. Compare only that region with the already-rendered
    # Viewer so the seal's own hover/active treatment cannot satisfy the
    # witness. This observes presentation state only; it does not infer any
    # execution or workflow fact.
    width, height = image.size
    box = (20, max(430, height - 320), min(560, width), max(440, height - 60))
    before = reference.crop(box).convert("L")
    after = image.crop(box).convert("L")
    histogram = ImageChops.difference(before, after).histogram()
    return sum(histogram[6:]) >= 1800


def changed_pixels(reference, image, box, threshold=6):
    before = reference.crop(box).convert("L")
    after = image.crop(box).convert("L")
    histogram = ImageChops.difference(before, after).histogram()
    return sum(histogram[threshold:])


def rank_handoff_frame(reference, image):
    # A real Static Plan rank activation must change both the Projection anchor
    # and the graph plane: the UI enters Schema and isolates one analyzer-derived
    # rank. Requiring both regions prevents the selected rank button's local
    # highlight from being mistaken for a complete analytical handoff.
    width, height = image.size
    projection_box = (760, 10, min(1090, width), min(180, height))
    graph_box = (50, 180, min(1050, width), min(520, height))
    return (
        changed_pixels(reference, image, projection_box) >= 250
        and changed_pixels(reference, image, graph_box) >= 2400
    )


def wait_for_frame(predicate, description, timeout):
    deadline = time.monotonic() + timeout
    last_geo = None
    last_image = None
    while time.monotonic() < deadline:
        try:
            last_geo, last_image = capture_window()
        except RuntimeError:
            time.sleep(0.2)
            continue
        if predicate(last_image):
            return last_geo, last_image
        time.sleep(0.2)

    if last_image is not None:
        out.parent.mkdir(parents=True, exist_ok=True)
        last_image.save(out)
        mean, stddev, color_count = frame_metrics(last_image)
        print(
            f"Timed out waiting for {description}: mean={mean:.2f}, "
            f"stddev={stddev:.2f}, colors={color_count}",
            file=sys.stderr,
        )
    else:
        print(f"Timed out waiting for {description}; no frame was readable", file=sys.stderr)
    print(app_log.read_text(errors="replace"), file=sys.stderr)
    sys.exit(1)


# Native CI geometry is intentionally fixed at 1100x750 by tauri.conf.json.
# These points sit well inside the corresponding real controls, avoiding the
# focus-order coupling that previously made screenshots depend on prior runs.
def click(x, y, settle=0.35):
    window.warp_pointer(x, y)
    d.sync()
    xtest.fake_input(d, X.ButtonPress, 1)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    time.sleep(settle)


def press_key(name, settle=0.12):
    keycode = d.keysym_to_keycode(XK.string_to_keysym(name))
    if keycode == 0:
        raise RuntimeError(f"X11 could not resolve key {name}")
    xtest.fake_input(d, X.KeyPress, keycode)
    xtest.fake_input(d, X.KeyRelease, keycode)
    d.sync()
    time.sleep(settle)


# A mapped WebKit window can briefly be an all-white backing surface before its
# first composited frame. Do not start navigation—or accept the plain first-run
# surface—until the actual application has painted.
wait_for_frame(painted_frame, "initial GIWRI application paint", 10.0)

# First-run card centers and continuation.
SUBDUED = (350, 390)
RITUAL = (550, 390)
DERANGED = (750, 390)
CONTINUE = (550, 585)

if surface == "first-run-subdued":
    click(*SUBDUED, settle=0.55)
elif surface == "first-run-deranged":
    click(*DERANGED, settle=0.75)
elif surface in {"selection", "selection-subdued", "selection-warning", "viewer", "viewer-subdued", "viewer-deranged", "viewer-inspector", "viewer-static-plan"}:
    if surface in {"selection-subdued", "viewer-subdued"}:
        profile = SUBDUED
    elif surface == "viewer-deranged":
        profile = DERANGED
    else:
        profile = RITUAL
    click(*profile, settle=0.2)
    click(*CONTINUE, settle=1.1)

    if surface == "selection-warning":
        # This surface intentionally launches outside an initialized project.
        # The first selection frame can still be the transient host-resolution
        # projection ("Reading project root"). Treat that frame as a baseline
        # and require the resolution instrument itself to visibly change before
        # accepting the warning capture. Because no valid project fixture exists
        # for this surface, that settled host result is necessarily the real
        # project-resolution warning rather than fabricated screenshot state.
        _, resolving_project = capture_window()
        warning_box = (190, 309, 910, 391)
        wait_for_frame(
            lambda image: changed_pixels(resolving_project, image, warning_box) >= 250,
            "settled project-resolution warning instrument",
            8.0,
        )

    if surface in {"selection", "selection-subdued", "viewer", "viewer-subdued", "viewer-deranged", "viewer-inspector", "viewer-static-plan"}:
        # Entering the Deranged operational surface initializes its static
        # WebGL field. On software-rendered native CI that transition can keep
        # the main thread occupied slightly longer than Ritual/Subdued. Wait
        # for the real selection surface to settle rather than racing the first
        # pointer event and accidentally capturing an unselected project.
        if surface == "viewer-deranged":
            time.sleep(1.2)
        # Single tracked Ritual fixture lives in the central catalog.
        click(550, 515, settle=0.65)

    if surface in {"viewer", "viewer-subdued", "viewer-deranged", "viewer-inspector", "viewer-static-plan"}:
        # Registered Viewer continuation, bottom-center of the selection field.
        # The canonical definition probe is asynchronous and native WebKitGTK
        # scheduling varies significantly between runs. Poll the actual rendered
        # graph instead of guessing a fixed settle interval; a painted loading
        # projection is not valid Viewer acceptance evidence.
        click(550, 690, settle=0.2)
        wait_for_frame(viewer_graph_frame, "canonical Ritual graph", 12.0)

    if surface == "viewer-inspector":
        # The canonical static definition selects its first authored node when
        # the Viewer opens. Exercise the real DEEPEN control on the resulting
        # graph-attached inspector so this frame validates the expanded
        # Why/Values/History instrument rather than another compact inspector.
        click(218, 234, settle=0.75)
    elif surface == "viewer-static-plan":
        # Summon the Static Plan edge instrument. The control is CSS-registered
        # 30px above the viewport bottom with a 35px minimum height, so activate
        # its actual vertical center from the mapped window geometry rather than
        # assuming the WebKit client drawable is exactly 750px high.
        static_geo, static_plan_baseline = capture_window()
        click(346, static_geo.height - 48, settle=0.15)
        _, materialized_plan = wait_for_frame(
            lambda image: materialized_lens_frame(static_plan_baseline, image),
            "summoned Static Plan lens",
            4.0,
        )

        # The pointer activation leaves focus on the durable Static Plan seal.
        # Traverse the ordinary focus order into the summoned instrument:
        # Dismiss is first, then the first real analyzer-derived rank control.
        # Activating that control must enter Schema and visibly isolate the
        # corresponding rank on the graph; no screenshot-only application state
        # or fabricated workflow fact is involved.
        press_key("Tab")
        press_key("Tab")
        press_key("Return", settle=0.15)
        wait_for_frame(
            lambda image: rank_handoff_frame(materialized_plan, image),
            "Static Plan rank handoff into Schema",
            4.0,
        )

try:
    geo, image = capture_window()
except RuntimeError as cause:
    print(str(cause), file=sys.stderr)
    sys.exit(1)

out.parent.mkdir(parents=True, exist_ok=True)
image.save(out)

mean, stddev, color_count = frame_metrics(image)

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