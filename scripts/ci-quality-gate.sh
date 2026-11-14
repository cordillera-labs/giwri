#!/usr/bin/env bash
set -euo pipefail

# The existing required 'quality' job is a cheap final verdict, not a second
# full workspace test runner. Inputs are outcomes of named GitHub Actions jobs.
# Fail closed for missing, skipped or unsuccessful code gates. Docs-only is the
# sole explicit exception and requires the expensive jobs to be skipped.

docs_only="${GIWRI_CI_DOCS_ONLY:-false}"
case "$docs_only" in
    true|false) ;;
    *) echo "quality: invalid docs-only classification: $docs_only" >&2; exit 1 ;;
esac

require() {
    local name="$1" actual="$2" expected="$3"
    if [[ "$actual" != "$expected" ]]; then
        printf 'quality: %s was %s; expected %s\n' "$name" "${actual:-missing}" "$expected" >&2
        return 1
    fi
    printf 'quality: %s: %s\n' "$name" "$actual"
}

require preflight "${GIWRI_CI_PREFLIGHT:-}" success

if [[ "$docs_only" == true ]]; then
    # A docs-only change is held to repository rules but builds no binaries.
    require smoke "${GIWRI_CI_SMOKE:-}" skipped
    require quality-checks "${GIWRI_CI_QUALITY_CHECKS:-}" skipped
    require test "${GIWRI_CI_TEST:-}" skipped
    require desktop "${GIWRI_CI_DESKTOP:-}" skipped
    require coverage-library "${GIWRI_CI_COVERAGE:-}" skipped
else
    require smoke "${GIWRI_CI_SMOKE:-}" success
    require quality-checks "${GIWRI_CI_QUALITY_CHECKS:-}" success
    require test "${GIWRI_CI_TEST:-}" success
    require desktop "${GIWRI_CI_DESKTOP:-}" success
    require coverage-library "${GIWRI_CI_COVERAGE:-}" success
fi

echo 'quality: all applicable verification gates satisfied'
