#!/usr/bin/env bash
set -euo pipefail

if ! command -v rustup >/dev/null 2>&1; then
  echo "rustup is required: https://rustup.rs" >&2
  exit 2
fi

# The repository's node graph — the pinned jscpd behind scripts/duplication.sh
# and the desktop application under apps/giwri-desktop — is one pnpm workspace,
# pinned by package.json's packageManager field and pnpm-lock.yaml. Node and
# pnpm are host requirements beside rustup rather than something CI discovers
# it is missing.
if ! command -v node >/dev/null 2>&1 || ! command -v pnpm >/dev/null 2>&1; then
  echo "node and pnpm are required (node >= 22) for scripts/duplication.sh and scripts/desktop-check.sh" >&2
  echo "On Ubuntu: sudo apt install nodejs, then 'corepack enable' or 'npm install -g pnpm@12.3.4'" >&2
  exit 2
fi

# The desktop application's Tauri host crate links against the system WebKitGTK
# stack: cargo check alone runs webkit2gtk-sys's build script, which resolves
# these through pkg-config. scripts/check.sh runs scripts/desktop-check.sh as
# part of the all-repository gate, so these are a requirement of the gate as a
# whole and not only of anyone building the desktop app. They are named here,
# with the exact install line, rather than discovered as a build-script error.
# A host that intentionally works only on the root Rust workspace can still run
# the individual root Cargo and script gates directly.
if ! pkg-config --exists webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0 gtk+-3.0 2>/dev/null; then
  echo "WARNING: the WebKitGTK development libraries the desktop application needs are missing." >&2
  echo "         scripts/check.sh includes scripts/desktop-check.sh and will fail its preflight." >&2
  echo "         sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev" >&2
fi

# Git is a host requirement with a floor, for the reason require-git-floor.sh
# gives; scripts/coverage.sh asks the same question before it builds anything.
bash "$(dirname "${BASH_SOURCE[0]}")/require-git-floor.sh"

# The version is rust-toolchain.toml's. A directory override would outrank that
# file, and earlier versions of this script set one.
rustup override unset
rustup toolchain install

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  cargo install cargo-llvm-cov --locked
fi

# The whole workspace, from the root, so apps/* resolve against the same lock.
(cd "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)" && pnpm install --frozen-lockfile --ignore-scripts)

git config core.hooksPath .githooks

echo "GIWRI development tooling installed. Pre-commit hooks are active."
