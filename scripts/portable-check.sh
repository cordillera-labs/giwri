#!/usr/bin/env bash
set -euo pipefail

# SHI-F2 detector: prove the sandbox crate still compiles for a non-Linux target,
# so the Linux-only helper binary and library stay behind their `cfg` gates and
# the manifest's non-Linux-build promise holds. `cargo check` does not link, and
# blake3 uses its pure-Rust backend off Linux (crates/giwri-domain/Cargo.toml), so
# this needs no cross C toolchain or cross linker — only the target's std.
#
# Scoped to two crates, and to their lib + bins (no `--all-targets`), on
# purpose. `giwri-sandbox` is the SHI-F2 subject — the helper binary is what the
# `cfg` gates have to keep off a non-Linux target — and excluding that crate's
# TLS test dev-dependencies (rustls/rcgen → aws-lc-sys) keeps a C crypto library
# out of the cross check, which an ordinary Linux host cannot build for a
# non-Linux target. `giwri-ritual` is named because it is the top of the pure
# layer: it pulls `giwri-grammar` and `giwri-domain` — parser, canonical
# encoder, recorded nouns — none of which may touch the operating system, and
# `giwri-sandbox`'s own edge reaches only part of that layer. Naming the top of
# the layer is what makes "these crates are portable" a compiled fact rather
# than a habit.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

TARGET="${GIWRI_PORTABLE_TARGET:-aarch64-apple-darwin}"

rustup target add "${TARGET}" >/dev/null 2>&1 || true
# Warnings are errors here: a Linux-only item left ungated compiles off Linux
# as dead code, and only this target can see it.
RUSTFLAGS="${RUSTFLAGS:-} -D warnings" \
    cargo check -p giwri-sandbox -p giwri-ritual --target "${TARGET}"
