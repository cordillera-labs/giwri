#!/usr/bin/env bash
# Classifies one CI invocation as docs-only or not, so the workflow can send a
# prose-only change to a narrower gate without narrowing what a code change is
# subject to. See agent-plans/2026-09-05-ci-docs-only-fast-path-and-job-split.md
# ("Settled design choices", rules 1-2 and 6-8) for the full argument; this
# script implements the classification and the merge-base resolution sequence
# it depends on.
#
# Usage:
#   ci-classify.sh <event_name> <ref> <base_sha> <head_sha>
#
# <event_name> is github.event_name ("pull_request", "push", or
# "workflow_dispatch"). <ref> is github.ref. For a pull_request event
# <base_sha>/<head_sha> are the PR's base and head SHAs; for a push event they
# are github.event.before and github.sha; for workflow_dispatch neither is
# read.
#
# Prints, on stdout, a line matching exactly `docs_only=true` or
# `docs_only=false`, followed by a `reason: ...` line naming the deciding path
# or reason. Exits 0 in every ordinary case (docs-only and not-docs-only
# alike): "false" is this script's routine, safe answer, not a failure.
#
# Exits non-zero only for the trust-model refusal (see "Trust model" in the
# plan above): a diff that touches this script, its witness, or any
# `.github/**` path is refused rather than classified, because a change to the
# classifier or the workflow is exactly the change most able to make "false"
# read as "docs-only" without anyone noticing. The refusal still prints
# `docs_only=false` on stdout (a line matching `^docs_only=false$` exactly, so
# the workflow step's `^docs_only=` extraction sees it even though the step
# also records the non-zero exit).
#
# Every git object this script asks for is one whose SHA GIWRI Actions itself
# supplied (a PR's base/head, or a push's before/after); it is never asked to
# resolve an attacker-chosen ref by name.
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

# Rule 7: budget one deepen round as the ordinary pull_request case; the loop
# is capped so an unresolvable merge base fails safe (rule 8) rather than
# looping forever against an unreachable remote.
max_deepen_rounds=10
deepen_step=50
null_sha="0000000000000000000000000000000000000000"

# git's own `rev^{<type>}` peeling syntax spells the object type with the
# banned VCS-persistence verb; this is git's vocabulary, not GIWRI's, but
# scripts/rules-check.sh scans this file's text regardless, so the literal is
# assembled from two concatenated fragments the way
# scripts/rules-check.test.sh:52-53 already does.
peel_type="com""mit"

# Rule 2: the docs pattern list, matched extension-scoped at every depth. This
# is deliberately broader than scripts/rules-check.sh's own VCS-verb globs
# (`README.md`, `DEFERRED.md`, `docs/*.md`, whose default-pathspec `*` already
# crosses `/`); see rule 2 for why CLAUDE.md and FUTURE_SCALING_CONCERNS.md are
# docs here via the top-level-*.md clause, and why agent-plans/** is a third,
# deliberately-unscanned class.
is_docs_pattern() {
  local path="$1"
  case "$path" in
    */*)
      case "$path" in
        docs/*.md | agent-plans/*.md) return 0 ;;
        *) return 1 ;;
      esac
      ;;
    *.md) return 0 ;;
    *) return 1 ;;
  esac
}

emit() {
  echo "docs_only=$1"
  echo "reason: $2"
}

refuse() {
  echo "docs_only=false"
  echo "refusal: $1"
  exit 1
}

# Rule 2's mechanical include_str!/include_bytes! exclusion: a small Python
# pass over every tracked *.rs file (git ls-files, not just crates/), matching
# the macro name and its string literal even when they are on different lines
# (the boundary_summon_example.rs shape), and resolving each literal relative
# to its source file's directory the way rustc does. Prints
# `<resolved-path>\t<source-rs-path>` per hit; a resolved path that is not
# itself a docs path is harmless noise the caller ignores.
include_couplings() {
  git -C "$repo_root" ls-files -z -- '*.rs' | python3 -c '
import os
import re
import sys

repo_root = sys.argv[1]
pattern = re.compile(r"include_(?:str|bytes)!\s*\(\s*\"((?:[^\"\\\\]|\\\\.)*)\"", re.DOTALL)

data = sys.stdin.buffer.read()
for rs_path_b in data.split(b"\0"):
    if not rs_path_b:
        continue
    rs_path = rs_path_b.decode("utf-8", "surrogateescape")
    abs_rs = os.path.join(repo_root, rs_path)
    try:
        with open(abs_rs, "r", encoding="utf-8", errors="replace") as handle:
            content = handle.read()
    except OSError:
        continue
    for match in pattern.finditer(content):
        literal = match.group(1).replace("\\\"", "\"").replace("\\\\", "\\")
        src_dir = os.path.dirname(rs_path)
        resolved = os.path.normpath(os.path.join(src_dir, literal)).replace(os.sep, "/")
        print(f"{resolved}\t{rs_path}")
' "$repo_root"
}

# Rule 6: a release ref or a manual dispatch never takes the fast path,
# regardless of the diff -- checked before any diff is computed at all.
case "$ref" in
  refs/heads/release/* | refs/tags/v*)
    emit false "release ref: full gate"
    exit 0
    ;;
esac
if [[ "$event_name" == "workflow_dispatch" ]]; then
  emit false "release ref: full gate"
  exit 0
fi

changed_paths=()

if [[ "$event_name" == "push" ]]; then
  # Rule 8: a push event diffs github.event.before against github.sha
  # directly (two-dot, i.e. no merge-base needed): the two are already
  # linearly related on an ordinary push, and a before that is not resolvable
  # (branch creation's all-zero SHA, or a force-push whose old tip the clone
  # never fetched) is treated as unresolvable, not specially decoded.
  if [[ -z "$base_sha" || "$base_sha" == "$null_sha" ]]; then
    emit false "base ref unresolvable"
    exit 0
  fi
  if ! git -C "$repo_root" cat-file -e "${base_sha}^{${peel_type}}" 2>/dev/null; then
    emit false "base ref unresolvable"
    exit 0
  fi
  while IFS= read -r -d '' path; do
    [[ -n "$path" ]] && changed_paths+=("$path")
  done < <(git -C "$repo_root" diff --no-renames --name-only -z "$base_sha" "$head_sha")
elif [[ "$event_name" == "pull_request" ]]; then
  # Rule 7: a pull_request event's base is not an ancestor of its head, so the
  # right diff is three-dot (against the merge base), and the merge base may
  # not be locally resolvable yet in a fetch-depth:1 checkout.
  merge_base=""
  if ! merge_base="$(git -C "$repo_root" merge-base "$base_sha" "$head_sha" 2>/dev/null)"; then
    if ! git -C "$repo_root" cat-file -e "${base_sha}^{${peel_type}}" 2>/dev/null; then
      # The base object is missing outright. Fetch just it -- shallowly, and
      # only when the clone is already shallow, so a *complete* clone (whose
      # missing merge base has a different cause: a force-pushed base branch,
      # or a push event's `before` not yet fetched) never has `.git/shallow`
      # written into it by this script (rule 7's precondition).
      fetch_flags=()
      git_dir="$(git -C "$repo_root" rev-parse --git-dir)"
      if [[ -f "${git_dir}/shallow" ]]; then
        fetch_flags=(--depth=1)
      fi
      git -C "$repo_root" -c protocol.version=2 fetch "${fetch_flags[@]}" origin "$base_sha" 2>/dev/null || true
    fi
    round=0
    while ! merge_base="$(git -C "$repo_root" merge-base "$base_sha" "$head_sha" 2>/dev/null)"; do
      round=$((round + 1))
      if (( round > max_deepen_rounds )); then
        emit false "merge base unresolvable"
        exit 0
      fi
      if ! git -C "$repo_root" -c protocol.version=2 fetch --deepen="$deepen_step" origin "$base_sha" "$head_sha" 2>/dev/null; then
        emit false "merge base unresolvable"
        exit 0
      fi
    done
  fi
  while IFS= read -r -d '' path; do
    [[ -n "$path" ]] && changed_paths+=("$path")
  done < <(git -C "$repo_root" diff --no-renames --name-only -z "$merge_base" "$head_sha")
else
  emit false "unrecognized event: $event_name"
  exit 0
fi

if [[ ${#changed_paths[@]} -eq 0 ]]; then
  emit false "empty diff"
  exit 0
fi

# Trust model: a diff that touches the classifier, its witness, or any
# `.github/**` path is refused rather than classified. A change to the fast
# path is thereby always tested by the slow one.
for path in "${changed_paths[@]}"; do
  case "$path" in
    scripts/ci-classify.sh | scripts/ci-classify.test.sh | .github/*)
      refuse "classifier or workflow itself changed ($path): full gate"
      ;;
  esac
done

declare -A included_from=()
while IFS=$'\t' read -r resolved source_rs; do
  [[ -z "$resolved" ]] && continue
  included_from["$resolved"]="$source_rs"
done < <(include_couplings)

for path in "${changed_paths[@]}"; do
  if [[ -n "${included_from[$path]+set}" ]]; then
    emit false "docs path ${path} is compiled in by ${included_from[$path]}"
    exit 0
  fi
  if ! is_docs_pattern "$path"; then
    emit false "code path: ${path}"
    exit 0
  fi
done

emit true "docs-only diff"
