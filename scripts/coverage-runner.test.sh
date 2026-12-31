#!/usr/bin/env bash
set -euo pipefail

# Witness that scripts/coverage-runner.sh runs every test exactly once, and
# fails when one fails, dies or goes missing. A stand-in plays the test binary.

runner="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/coverage-runner.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cat >"$work/binary" <<'BINARY'
#!/usr/bin/env bash
if [ "$1" = --list ]; then
  for n in $(seq "$TESTS"); do echo "suite::test_$n: test"; done
  exit 0
fi
[ "$1 $2" = "--exact --test-threads=1" ] || { echo "ordinary run: $*"; exit 0; }
shift 2
passed=0 failed=0
for name in "$@"; do
  echo "$name" >>"$RAN"
  case "$name" in
    "${DIES:-}") kill -KILL $$ ;;
    "${FAILS:-}") failed=$((failed + 1)) ;;
    "${VANISHES:-}") ;;
    *) passed=$((passed + 1)) ;;
  esac
done
echo "test result: ok. $passed passed; $failed failed; 0 ignored; 0 measured; 0 filtered out"
[ "$failed" -eq 0 ]
BINARY
chmod +x "$work/binary"

run() {
  : >"$work/ran"
  env RAN="$work/ran" "$@" bash "$runner" "$work/binary" >"$work/out" 2>&1
}
refuse() {
  if run "$@"; then
    echo "coverage-runner witness: accepted $*" >&2
    exit 1
  fi
}

run TESTS=30 || { cat "$work/out" >&2; exit 1; }
diff <(sort "$work/ran") <(for n in $(seq 30); do echo "suite::test_$n"; done | sort)
grep -q '30 of 30 tests ran' "$work/out"
run TESTS=0
grep -q '0 of 0 tests ran' "$work/out"

refuse TESTS=30 FAILS=suite::test_7
refuse TESTS=30 DIES=suite::test_7
refuse TESTS=30 VANISHES=suite::test_7
grep -q '30 tests are listed and 29 ran' "$work/out"

env RAN="$work/ran" TESTS=30 bash "$runner" "$work/binary" one_filter | grep -q 'ordinary run: one_filter'
echo "Coverage runner witnesses passed."
