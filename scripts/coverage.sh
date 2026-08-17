#!/usr/bin/env bash
set -euo pipefail

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "cargo-llvm-cov is required. Run ./scripts/bootstrap-dev.sh first." >&2
  exit 2
fi

cargo llvm-cov \
  --workspace \
  --all-features \
  --fail-under-lines 100 \
  --fail-under-functions 100 \
  --fail-under-regions 100 \
  --show-missing-lines
