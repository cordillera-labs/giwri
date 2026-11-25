#!/usr/bin/env bash
set -euo pipefail

# Local, deliberately narrow edit/test loop; not a release or merge gate.
# Uses real integration tests, not mocked product behavior. Existing compiled
# targets are reused on warm runs; first builds may take substantially longer.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if ! command -v cargo >/dev/null 2>&1; then
    echo 'smoke: cargo is required; install the Rust toolchain first' >&2
    exit 2
fi

log="$(mktemp)"
trap 'rm -f "$log"' EXIT
started="$SECONDS"
passed=0

run_target() {
    local name="$1"
    shift
    local start="$SECONDS"
    printf '\n==> smoke: %s\n' "$name"
    : > "$log"
    # Cargo exits successfully when an exact test filter matches ZERO tests.
    # A smoke gate must not silently count that as a passing observation.
    if ! cargo test --locked --all-features "$@" 2>&1 | tee "$log"; then
        printf 'smoke: failed: %s\n' "$name" >&2
        exit 1
    fi
    if ! grep -Eq '^test result: ok\. [1-9][0-9]* passed; 0 failed;' "$log"; then
        printf 'smoke: %s ran no passing tests or gave no valid result\n' "$name" >&2
        exit 1
    fi
    passed=$((passed + 1))
    printf 'smoke: %s passed in %ss\n' "$name" "$((SECONDS - start))"
}

# Parse and reject invalid authored Boundary Summons at the grammar boundary.
run_target 'Grammar admission and refusal' \
    -p giwri-grammar --test boundary_summon_surface

# Real durable registry: finalize, drop the handle, reopen and verify.
run_target 'Durable registry reopen' \
    -p giwri-store --lib \
    durable_registry::tests::a_finalized_admission_survives_the_process_that_made_it -- --exact

# The real binary crosses admission/Capture/Publish; a repeat visit must
# refuse overwrite rather than silently change the published artifact.
run_target 'CLI Capture/Publish and overwrite refusal' \
    -p giwri-cli --test boundary_summon_execution \
    the_boundary_example_runs_admission_capture_reobserve_vigil_and_publish -- --exact

# The real binary accounts for mixed terminal outcomes as a fraction.
run_target 'CLI terminal outcome classification' \
    -p giwri-cli --test bounded_review_execution \
    actual_cli_reports_a_fractional_mixed_terminal_outcome -- --exact

# A separately invoked real CLI resolves recorded lineage even when the
# original Ritual file is replaced with invalid text.
run_target 'CLI durable why history' \
    -p giwri-cli --test why_workflow_history

printf '\nsmoke: All %s smoke targets passed in %ss (warm-run target: <60s).\n' \
    "$passed" "$((SECONDS - started))"
printf 'smoke: This is not the full gate; run ./scripts/check.sh before finalizing.\n'
