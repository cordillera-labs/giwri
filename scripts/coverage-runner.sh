#!/usr/bin/env bash
set -euo pipefail

# Cargo runs each instrumented test binary through this (scripts/coverage.sh
# names it as the target's runner). It runs every test of the binary, a few at
# a time, in single-threaded processes: one per core at once.
#
# The threads of one instrumented process write the same coverage counters, and
# the cores spend their time passing those cache lines around. Measured
# 2026-12-31 on four cores, 28 tests of giwri-cli took 340 CPU-seconds as four
# threads and 50 as four processes.

binary="$1"
shift
# A filter was asked for, so the caller wants the ordinary run.
if [ "$#" -gt 0 ]; then
  exec "$binary" "$@"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Slow tests are often neighbours, so each batch takes names from far apart.
"$binary" --list --format terse | sed -n 's/: test$//p' |
  awk '{ print NR % 16, $0 }' | sort -n -s -k1,1 | cut -d' ' -f2- >"$work/names"
listed="$(wc -l <"$work/names")"

run_batch() {
  local log status=0
  log="$(mktemp "$1/log.XXXXXX")"
  "$2" --exact --test-threads=1 "${@:3}" >"$log" 2>&1 || status=1
  # Whole logs, one at a time, so that two processes' lines never mix.
  flock "$1/names" cat "$log"
  return "$status"
}
export -f run_batch

failed=0
xargs -r -d '\n' -P "$(nproc)" -n 4 bash -c 'run_batch "$@"' run_batch "$work" "$binary" \
  <"$work/names" || failed=1

# A process that died, or a name that matched nothing, must not read as a pass.
counted="$(find "$work" -name 'log.*' -exec cat {} + | awk '
  /^test result: / { passed += $4; failed += $6; ignored += $8 }
  END { print passed + failed + ignored + 0 }')"
printf 'coverage-runner: %s of %s tests ran in %s\n' "$counted" "$listed" "${binary##*/}"
if [ "$failed" -ne 0 ]; then
  echo "coverage-runner: a test failed" >&2
  exit 1
fi
if [ "$counted" -ne "$listed" ]; then
  echo "coverage-runner: $listed tests are listed and $counted ran" >&2
  exit 1
fi
