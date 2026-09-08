#!/usr/bin/env bash
set -euo pipefail

# SHI-F2 detector: prove the sandbox crate still compiles for a non-Linux target,
# so the Linux-only helper binary and library stay behind their `cfg` gates and
# the manifest's non-Linux-build promise holds. `cargo check` does not link, and
# blake3 uses its pure-Rust backend off Linux (crates/giwri-domain/Cargo.toml), so
# this needs no cross C toolchain or cross linker — only the target's std.
#
# Scoped to `giwri-sandbox`, and to its lib + bins (no `--all-targets`), on
# purpose: the helper binary is the SHI-F2 subject, and excluding the crate's
# TLS test dev-dependencies (rustls/rcgen → aws-lc-sys) keeps a C crypto library
# out of the cross check, which an ordinary Linux host cannot build for a
# non-Linux target.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

TARGET="${GIWRI_PORTABLE_TARGET:-aarch64-apple-darwin}"

rustup target add "${TARGET}" >/dev/null 2>&1 || true
cargo check -p giwri-sandbox --target "${TARGET}"
