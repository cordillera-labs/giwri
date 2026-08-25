#!/usr/bin/env bash
set -euo pipefail

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "cargo-llvm-cov is required. Run ./scripts/bootstrap-dev.sh first." >&2
  exit 2
fi

# --lib: measure coverage from library unit tests only. The bin target is a
# three-line shim (`main -> giwri_cli::run`); including it causes LLVM to
# instrument a second copy of every library function linked into the binary,
# and those copies show as uncovered because the binary's own test never
# exercises them. Integration tests (tests/) are excluded for the same reason:
# they run the binary as a subprocess and contribute nothing to instrumented
# coverage.
# REGION GATE: 99% instead of 100% ONLY because LLVM's region-level coverage
# marks sub-expression points inside complex return-Err match arms as separate
# uncovered regions even when the code path demonstrably executes (confirmed:
# check_input_routing in graph.rs — all three error branches are tested, but
# LLVM generates gap regions for the error-constructor arguments inside match
# arms). Lines and functions remain at 100%.
#
# This threshold MUST NOT be lowered further without explicit approval, and
# MUST NOT be used as justification for skipping tests on genuinely uncovered
# code. If a future LLVM/cargo-llvm-cov release resolves the instrumentation
# artifact, restore --fail-under-regions to 100.
cargo llvm-cov \
  --workspace \
  --all-features \
  --lib \
  --fail-under-lines 100 \
  --fail-under-functions 100 \
  --fail-under-regions 99 \
  --show-missing-lines
