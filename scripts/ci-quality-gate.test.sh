#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
gate="$root/scripts/ci-quality-gate.sh"

code=(GIWRI_CI_DOCS_ONLY=false GIWRI_CI_PREFLIGHT=success GIWRI_CI_SMOKE=success
    GIWRI_CI_QUALITY_CHECKS=success GIWRI_CI_TEST=success
    GIWRI_CI_DESKTOP=success GIWRI_CI_COVERAGE=success)
docs=(GIWRI_CI_DOCS_ONLY=true GIWRI_CI_PREFLIGHT=success GIWRI_CI_SMOKE=skipped
    GIWRI_CI_QUALITY_CHECKS=skipped GIWRI_CI_TEST=skipped
    GIWRI_CI_DESKTOP=skipped GIWRI_CI_COVERAGE=skipped)

must_pass() {
    if ! env "$@" bash "$gate" >/dev/null; then
        echo 'quality gate witness: expected success' >&2
        exit 1
    fi
}
must_fail() {
    if env "$@" bash "$gate" >/dev/null 2>&1; then
        echo 'quality gate witness: false success' >&2
        exit 1
    fi
}

must_pass "${code[@]}"
must_pass "${docs[@]}"
for stage in PREFLIGHT SMOKE QUALITY_CHECKS TEST DESKTOP COVERAGE; do
    for result in failure skipped cancelled; do
        must_fail "${code[@]}" "GIWRI_CI_${stage}=$result"
    done
done
for stage in SMOKE QUALITY_CHECKS TEST DESKTOP COVERAGE; do
    for result in success failure; do
        must_fail "${docs[@]}" "GIWRI_CI_${stage}=$result"
    done
done
must_fail "${code[@]}" GIWRI_CI_DOCS_ONLY=unexpected
must_fail "${code[@]}" GIWRI_CI_TEST=
echo 'GIWRI required-quality status witnesses passed.'
