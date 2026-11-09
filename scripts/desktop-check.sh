#!/usr/bin/env bash
set -euo pipefail

# Everything the CI `desktop` job runs, in one place, so the local gate and CI
# cannot drift on what the desktop application is held to: install the pinned
# node workspace, typecheck it, lint it, build it, gate its dependency graph,
# and then run the Tauri host crate's own Cargo checks.
#
# The Tauri crate is a satellite Cargo workspace (the lints/giwri_lints and
# tools/complexity pattern), so the root workspace's clippy, tests, coverage,
# dylint, portable check, packaging build, and `cargo deny` never absorb the
# ~700-crate Tauri graph. That isolation is about Cargo's workspace commands
# and is NOT an exemption from the repository's top-level quality gate:
# scripts/check.sh runs this script, deliberately, because once GIWRI has a
# first-class desktop application the all-repository gate should fail when that
# application cannot pass its own checks (docs/engineering-rules.md).
#
# Usage:
#   scripts/desktop-check.sh                  the whole desktop gate
#   scripts/desktop-check.sh --preflight-only the host preflights and nothing
#                                             else — what the desktop job would
#                                             refuse a host for, in seconds and
#                                             without building anything. This
#                                             is also how
#                                             scripts/desktop-check.test.sh
#                                             witnesses the library preflight
#                                             without a Tauri build.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

manifest="apps/giwri-desktop/src-tauri/Cargo.toml"

preflight_only=false
case "${1:-}" in
    '')
        ;;
    --preflight-only)
        preflight_only=true
        ;;
    *)
        printf "desktop-check.sh: unrecognized argument '%s'\n" "$1" >&2
        printf 'usage: scripts/desktop-check.sh [--preflight-only]\n' >&2
        exit 2
        ;;
esac

# A gate build is thrown away, and `target/*/incremental` is a large fraction of
# what a build tree costs — which is what fails a gate mid-run on a tight
# volume, with errors that do not say "no space". scripts/check.sh says the
# same thing about the root build; this script is reached both through it and
# directly, so it makes the same choice itself rather than depending on its
# caller. CARGO_TARGET_DIR is deliberately left alone: the satellite crate's
# own default target directory must not collide with the root build tree.
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"

# --- host preflights, stated before anything uses them ---------------------

if ! command -v node >/dev/null 2>&1 || ! command -v pnpm >/dev/null 2>&1; then
    echo "the desktop gate cannot run on this host. Missing: node and pnpm (node >= 22)" >&2
    echo "On Ubuntu: sudo apt install nodejs, then 'corepack enable' or 'npm install -g pnpm@12.3.4'" >&2
    echo "The Cordillera Labs dev bootstrap (scripts/bootstrap-dev.sh) names them too." >&2
    exit 1
fi

# The WebKitGTK stack the Tauri host crate links against. `cargo check` alone is
# enough to need it: webkit2gtk-sys's build script resolves these through
# pkg-config and fails inside a build script otherwise, which is a far less
# legible refusal than this one. A host that lacks them is unsuitable for this
# gate and is told so where the log begins, with the exact install line
# (docs/engineering-rules.md, "Silence is not success"). Nothing here installs
# anything with sudo: provisioning a runner is an owner action.
desktop_library_preflight() {
    if ! command -v pkg-config >/dev/null 2>&1; then
        echo "the desktop gate needs pkg-config to find the WebKitGTK development libraries." >&2
        echo "sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev" >&2
        return 1
    fi
    if ! pkg-config --exists webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0 gtk+-3.0; then
        echo "the desktop application's host libraries are missing on this host." >&2
        echo "The Tauri host crate links against WebKitGTK; cargo check runs webkit2gtk-sys's build script." >&2
        echo "sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev" >&2
        return 1
    fi
}

# Both preflights run here, before the node half, so a host that lacks the
# libraries is refused where the log begins rather than after the install,
# typecheck, lint, build, and registry audit it would otherwise pay for first.
desktop_library_preflight

if [ "${preflight_only}" = true ]; then
    echo "GIWRI desktop gate preflights passed."
    exit 0
fi

# --- the node half ---------------------------------------------------------

# --frozen-lockfile so the lock is what gets installed rather than something
# resolved fresh, and --ignore-scripts so no package's install script runs on a
# developer host or a runner.
pnpm install --frozen-lockfile --ignore-scripts
pnpm --filter giwri-desktop check
if ! pnpm --filter giwri-desktop lint; then
    echo "desktop formatter/lint gate failed; formatter diff follows:" >&2
    pnpm --filter giwri-desktop format
    git diff -- apps/giwri-desktop >&2
    exit 1
fi
pnpm --filter giwri-desktop build
# The layout witness (apps/giwri-desktop/tests/layout): the real frontend in
# Playwright's WebKit, the engine family the Tauri host ships on Linux, at the
# native capture size, with host facts from a test-only fixture. It asserts
# component geometry (no overlaps, nothing clipped, readable sizes and
# contrast) and waits only on observable state. The browser build is pinned by
# the exact @playwright/test version and cached per host; `install` is a no-op
# once it is present.
pnpm --filter giwri-desktop exec playwright install webkit
# Playwright's WebKit needs host libraries a runner may lack. Launch it once
# and refuse here, with Playwright's own install line, rather than as two
# dozen identical test errors. Installing them needs sudo, so, like the
# WebKitGTK packages above, provisioning them is an owner action.
layout_launch_log="$(mktemp)"
if ! (cd apps/giwri-desktop && node -e 'require("@playwright/test").webkit.launch().then((browser) => browser.close())') >"${layout_launch_log}" 2>&1; then
    echo "the desktop gate's layout witness cannot start Playwright's WebKit on this host." >&2
    cat "${layout_launch_log}" >&2
    echo "Install the missing libraries Playwright names above, for example:" >&2
    echo "sudo pnpm --filter giwri-desktop exec playwright install-deps webkit" >&2
    rm -f "${layout_launch_log}"
    exit 1
fi
rm -f "${layout_launch_log}"
pnpm --filter giwri-desktop layout-check
bash ./scripts/node-supply-chain.sh

# --- the Rust half ---------------------------------------------------------

# --all-features on both, as the root gate passes it: the crate declares no
# features today, and the flag is what keeps that fact from becoming a gap
# the day it does.
cargo fmt --check --manifest-path "${manifest}"
cargo clippy --all-targets --all-features --manifest-path "${manifest}" -- -D warnings
cargo test --all-features --manifest-path "${manifest}"
# The satellite workspace is excluded from the root workspace and so is
# invisible to the root `cargo deny check`; apps/giwri-desktop/src-tauri/deny.toml
# gates its graph separately (docs/engineering-rules.md, "Supply-chain gate").
cargo deny --manifest-path "${manifest}" check

echo "GIWRI desktop gate passed."
