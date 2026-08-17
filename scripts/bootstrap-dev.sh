#!/usr/bin/env bash
set -euo pipefail

if ! command -v rustup >/dev/null 2>&1; then
  echo "rustup is required: https://rustup.rs" >&2
  exit 2
fi

rustup toolchain install stable --profile minimal --component rustfmt,clippy,llvm-tools-preview
rustup override set stable

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  cargo install cargo-llvm-cov --locked
fi

git config core.hooksPath .githooks

echo "GIWRI development tooling installed. Pre-commit hooks are active."
