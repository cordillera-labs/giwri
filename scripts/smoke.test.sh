#!/usr/bin/env bash
set -euo pipefail

# An adversarial witness for the local smoke selection. No Rust build or
# network needed: replace cargo itself to assert the selected targets and
# prove missing, ignored, and failing tests cannot masquerade as success.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"

cat > "$tmp/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "$MOCK_CALLS"
mode="$(cat "$MOCK_MODE")"
case "$mode" in
    failed) echo 'mock compilation failure' >&2; exit 101 ;;
    zero) echo 'test result: ok. 0 passed; 0 failed; 0 ignored; 1 filtered out'; exit 0 ;;
    ignored) echo 'test result: ok. 0 passed; 0 failed; 1 ignored; 0 filtered out'; exit 0 ;;
    malformed) echo 'some other output'; exit 0 ;;
    *) echo 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'; exit 0 ;;
esac
CARGO
chmod +x "$tmp/bin/cargo"
export PATH="$tmp/bin:$PATH" MOCK_CALLS="$tmp/calls" MOCK_MODE="$tmp/mode"

printf 'passing\n' > "$MOCK_MODE"
: > "$MOCK_CALLS"
bash "$root/scripts/smoke.sh" > "$tmp/out" 2>&1
[ "$(wc -l < "$MOCK_CALLS")" -eq 5 ] || { cat "$MOCK_CALLS" >&2; exit 1; }
# No workspace-wide suite: exactly five independently targeted invocations.
! grep -Eq -- '--workspace|--doc|--all-targets' "$MOCK_CALLS"
grep -q -- '-p giwri-grammar --test boundary_summon_surface' "$MOCK_CALLS"
grep -q -- '-p giwri-store --lib durable_registry::tests::a_finalized_admission_survives_the_process_that_made_it -- --exact' "$MOCK_CALLS"
grep -q -- '-p giwri-cli --test boundary_summon_execution the_boundary_example_runs_admission_capture_reobserve_vigil_and_publish -- --exact' "$MOCK_CALLS"
grep -q -- '-p giwri-cli --test bounded_review_execution actual_cli_reports_a_fractional_mixed_terminal_outcome -- --exact' "$MOCK_CALLS"
grep -q -- '-p giwri-cli --test why_workflow_history' "$MOCK_CALLS"
grep -q 'All 5 smoke targets passed' "$tmp/out"

for mode in zero ignored malformed failed; do
    printf '%s\n' "$mode" > "$MOCK_MODE"
    : > "$MOCK_CALLS"
    if bash "$root/scripts/smoke.sh" > "$tmp/out" 2>&1; then
        echo "smoke witness: '$mode' reported a false pass" >&2
        exit 1
    fi
    [ "$(wc -l < "$MOCK_CALLS")" -eq 1 ] || {
        echo "smoke witness: '$mode' did not stop at the first failing target" >&2
        exit 1
    }
done

echo 'GIWRI local smoke-selection witnesses passed.'
