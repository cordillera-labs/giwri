#!/usr/bin/env bash
set -euo pipefail

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "cargo-llvm-cov is required. Run ./scripts/bootstrap-dev.sh first." >&2
  exit 2
fi

# --lib --bins: measure coverage from library and binary unit tests only.
# Integration tests (tests/) run the binary as a subprocess and contribute
# nothing to instrumented coverage; including them causes linked-but-uncalled
# library functions to appear as uncovered regions.
cargo llvm-cov \
  --workspace \
  --all-features \
  --lib --bins \
  --fail-under-lines 100 \
  --fail-under-functions 100 \
  --fail-under-regions 100 \
  --show-missing-lines
