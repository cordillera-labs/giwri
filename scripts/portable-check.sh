#!/usr/bin/env bash
set -euo pipefail

# SHI-F2 detector: prove the sandbox crate still compiles for a non-Linux target,
# so the Linux-only helper binary and library stay behind their `cfg` gates and
# the manifest's non-Linux-build promise holds. `cargo check` does not link, and
# blake3 uses its pure-Rust backend off Linux (crates/giwri-core/Cargo.toml), so
# this needs no cross C toolchain or cross linker — only the target's std.
#
# Scoped to `giwri-sandbox` on purpose: it is the crate the promise is about, and
# checking it alone avoids the OCI provider's C crypto dependencies (aws-lc-sys,
# zstd-sys, …) that a whole-workspace foreign-target check would drag in.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

TARGET="${GIWRI_PORTABLE_TARGET:-aarch64-apple-darwin}"

rustup target add "${TARGET}" >/dev/null 2>&1 || true
cargo check -p giwri-sandbox --all-targets --target "${TARGET}"
