#!/usr/bin/env bash
set -euo pipefail

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "cargo-llvm-cov is required. Run ./scripts/bootstrap-dev.sh first." >&2
  exit 2
fi

# The provenance tests hold the observer to answering about a real repository,
# which a Git below its floor never does. Refused here, in seconds, rather than
# fourteen failures after the instrumented build.
bash "$(dirname "${BASH_SOURCE[0]}")/require-git-floor.sh"

# The tests' own files go to memory where the host allows it; build output does
# not. Tests may leave directories closed, so they are opened before removal.
lcov_export=""
memory_tmpdir="$(bash "$(dirname "${BASH_SOURCE[0]}")/test-tmpdir.sh" "$$")"
cleanup() {
  rm -f "$lcov_export"
  if [ -n "$memory_tmpdir" ]; then
    chmod -R u+rwX "$memory_tmpdir"
    rm -rf "$memory_tmpdir"
  fi
}
trap cleanup EXIT
if [ -n "$memory_tmpdir" ]; then
  export TMPDIR="$memory_tmpdir"
fi

# --lib: measure instrumented coverage from library targets only. The bin target
# is a three-line shim (`main -> giwri_cli::run`); including it causes LLVM to
# instrument a second copy of every library function linked into the binary,
# and those copies show as uncovered because the binary's own test never
# exercises them. Cargo integration tests and doctests are deliberately outside
# this measurement contract. They are executed independently by
# `cargo test --workspace --all-features` in scripts/check.sh and CI, so this
# script cannot silently substitute a narrower coverage run for the ordinary
# test suite.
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
#
# LINE GATE: enforced at exactly zero uncovered lines, but measured through the
# lcov export below rather than `--fail-under-lines`. LLVM's text summary counts
# a source line as missed when any coverage region on it is missed; LCOV's DA
# record answers whether the line itself was executed at all. Those can differ:
# on rustc 1.98.0 / cargo-llvm-cov 0.9.0, this workspace's summary reported 21
# missed lines, while `--show-missing-lines` listed none and the LCOV export had
# no `DA:<line>,0` records. The report's JSON segment columns locate the
# zero-count regions on those otherwise-hit lines. In the first slice-3 run,
# LCOV found seven genuinely uncovered lines: one local-config error path, four
# Capture error/refusal branches, and two lines in one test's mismatch arm.
# Those were covered before this gate passed.
# Keep the property enforced here: any genuinely unexecuted line has a `DA:<line>,0`
# record, which fails the gate and is printed. Revisit this comparison if the
# LLVM exporter changes its line semantics.
# Each binary's tests run in one process per core rather than one thread per
# core; scripts/coverage-runner.sh says why. Those processes share a few profile
# files per binary, where one file each would take gigabytes.
host="$(rustc -vV | sed -n 's/^host: //p' | tr 'a-z-' 'A-Z_')"
export "CARGO_TARGET_${host}_RUNNER=bash $(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/coverage-runner.sh"
export LLVM_PROFILE_FILE_NAME="giwri-%4m.profraw"

cargo llvm-cov \
  --workspace \
  --all-features \
  --lib \
  --fail-under-functions 100 \
  --fail-under-regions 99 \
  --show-missing-lines

lcov_export="$(mktemp)"
cargo llvm-cov report --lcov >"$lcov_export"

# `DA:<line>,<count>` may carry a third field — lcov writes a checksum there
# when the exporter is asked for one — so the count is matched as its own field
# rather than as the end of the record. Anchoring on the end would make a
# checksum-bearing export report zero uncovered lines whatever it held.
uncovered="$(awk -F: '/^SF:/ { file = $2 } /^DA:[0-9]+,0(,|$)/ { split($2, hit, ","); print file ":" hit[1] }' "$lcov_export")"
if [ -n "$uncovered" ]; then
  echo "LINE GATE FAILED: uncovered line(s) in the lcov export:" >&2
  echo "$uncovered" >&2
  exit 1
fi
echo "Line gate passed: zero uncovered lines in the lcov export."
