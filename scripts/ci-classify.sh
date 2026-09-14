#!/usr/bin/env bash
# Classify a revision by the repository artifacts it can actually affect.
# Expensive GIWRI core gates are opt-in: an unrelated path does not acquire
# core significance merely because it is not documentation.
set -euo pipefail

if [[ $# -ne 4 ]]; then
  echo "Usage: ci-classify.sh <event_name> <ref> <base_sha> <head_sha>" >&2
  exit 2
fi

event_name="$1"
ref="$2"
base_sha="$3"
head_sha="$4"
repo_root="${GIWRI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"

max_deepen_rounds=10
deepen_step=50
null_sha="0000000000000000000000000000000000000000"
peel_type="com""mit"

emit() {
  echo "core_changed=$1"
  echo "quality_changed=$2"
  echo "test_changed=$3"
  echo "coverage_changed=$4"
  echo "reason: $5"
}

full_gate() {
  emit true true true true "$1"
}

refuse() {
  full_gate "$1"
  exit 1
}

# A file outside the Rust workspace is still a core input when Rust embeds it
# directly. Keep that coupling mechanical rather than growing an exception list.
include_couplings() {
  git -C "$repo_root" ls-files -z -- '*.rs' | python3 -c '
import os
import re
import sys

repo_root = sys.argv[1]
pattern = re.compile(r"include_(?:str|bytes)!\s*\(\s*\"((?:[^\"\\\\]|\\\\.)*)\"", re.DOTALL)
data = sys.stdin.buffer.read()
for raw in data.split(b"\0"):
    if not raw:
        continue
    src = raw.decode("utf-8", "surrogateescape")
    try:
        with open(os.path.join(repo_root, src), "r", encoding="utf-8", errors="replace") as handle:
            content = handle.read()
    except OSError:
        continue
    for match in pattern.finditer(content):
        literal = match.group(1).replace("\\\"", "\"").replace("\\\\", "\\")
        resolved = os.path.normpath(os.path.join(os.path.dirname(src), literal)).replace(os.sep, "/")
        print(f"{resolved}\t{src}")
' "$repo_root"
}

# Release/package validation is intentionally exhaustive, regardless of diff.
case "$ref" in
  refs/heads/release/* | refs/tags/v*)
    full_gate "release ref: full gate"
    exit 0
    ;;
esac
if [[ "$event_name" == "workflow_dispatch" ]]; then
  full_gate "manual dispatch: full gate"
  exit 0
fi

changed_paths=()
if [[ "$event_name" == "push" ]]; then
  if [[ -z "$base_sha" || "$base_sha" == "$null_sha" ]] || \
     ! git -C "$repo_root" cat-file -e "${base_sha}^{${peel_type}}" 2>/dev/null; then
    full_gate "base ref unresolvable"
    exit 0
  fi
  while IFS= read -r -d '' path; do
    [[ -n "$path" ]] && changed_paths+=("$path")
  done < <(git -C "$repo_root" diff --no-renames --name-only -z "$base_sha" "$head_sha")
elif [[ "$event_name" == "pull_request" ]]; then
  merge_base=""
  if ! merge_base="$(git -C "$repo_root" merge-base "$base_sha" "$head_sha" 2>/dev/null)"; then
    if ! git -C "$repo_root" cat-file -e "${base_sha}^{${peel_type}}" 2>/dev/null; then
      fetch_flags=()
      git_dir="$(git -C "$repo_root" rev-parse --git-dir)"
      [[ -f "${git_dir}/shallow" ]] && fetch_flags=(--depth=1)
      git -C "$repo_root" -c protocol.version=2 fetch "${fetch_flags[@]}" origin "$base_sha" 2>/dev/null || true
    fi
    round=0
    while ! merge_base="$(git -C "$repo_root" merge-base "$base_sha" "$head_sha" 2>/dev/null)"; do
      round=$((round + 1))
      if (( round > max_deepen_rounds )); then
        full_gate "merge base unresolvable"
        exit 0
      fi
      if ! git -C "$repo_root" -c protocol.version=2 fetch --deepen="$deepen_step" origin "$base_sha" "$head_sha" 2>/dev/null; then
        full_gate "merge base unresolvable"
        exit 0
      fi
    done
  fi
  while IFS= read -r -d '' path; do
    [[ -n "$path" ]] && changed_paths+=("$path")
  done < <(git -C "$repo_root" diff --no-renames --name-only -z "$merge_base" "$head_sha")
else
  full_gate "unrecognized event: $event_name"
  exit 0
fi

if [[ ${#changed_paths[@]} -eq 0 ]]; then
  full_gate "empty diff"
  exit 0
fi

# Changes to the classifier or the workflow consuming its answers prove the
# classifier under the full gate. Other workflows are independent boundaries.
for path in "${changed_paths[@]}"; do
  case "$path" in
    scripts/ci-classify.sh | scripts/ci-classify.test.sh | .github/workflows/ci.yml)
      refuse "classifier or core CI workflow changed ($path): full gate"
      ;;
  esac
done

declare -A included_from=()
while IFS=$'\t' read -r resolved source_rs; do
  [[ -n "$resolved" ]] && included_from["$resolved"]="$source_rs"
done < <(include_couplings)

core=false
quality=false
test=false
coverage=false
reason="no core-gate inputs changed"

for path in "${changed_paths[@]}"; do
  path_core=false

  if [[ -n "${included_from[$path]+set}" ]]; then
    path_core=true
    reason="embedded Rust input: ${path} from ${included_from[$path]}"
  else
    case "$path" in
      crates/* | Cargo.toml | Cargo.lock | rust-toolchain.toml)
        path_core=true
        reason="core input: ${path}"
        ;;
    esac
  fi

  if [[ "$path_core" == true ]]; then
    core=true
    quality=true
    test=true
    coverage=true
    continue
  fi

  # Quality-only inputs alter static analysis, dependency policy, duplication,
  # linting, portability checks, or the complexity report without changing the
  # executable/test artifact itself.
  case "$path" in
    clippy.toml | deny.toml | lints/* | tools/complexity/* | package.json | package-lock.json | \
    scripts/duplication-baseline.json | scripts/duplication-judge.py | scripts/duplication.sh | \
    scripts/duplication.test.sh | scripts/lib/duplication-scan.sh | scripts/dylint.sh | \
    scripts/portable-check.sh | scripts/complexity.sh | scripts/threshold-dependency-check.py)
      quality=true
      [[ "$reason" == "no core-gate inputs changed" ]] && reason="quality input: ${path}"
      ;;
  esac

  case "$path" in
    scripts/require-git-floor.sh)
      test=true
      coverage=true
      [[ "$reason" == "no core-gate inputs changed" ]] && reason="test/coverage input: ${path}"
      ;;
    scripts/coverage.sh)
      coverage=true
      [[ "$reason" == "no core-gate inputs changed" ]] && reason="coverage input: ${path}"
      ;;
  esac
done

emit "$core" "$quality" "$test" "$coverage" "$reason"
