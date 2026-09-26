#!/usr/bin/env bash
# One-time repository-wide Actions artifact sweep.
#
# This is deliberately broader than retire-superseded-artifacts.sh. That script
# preserves one artifact per rolling slot and is appropriate for normal runs;
# this sweep also removes the last artifact left behind by CLOSED pull requests.
#
# Known families:
#   giwri-deb-*                  development/release package artifacts
#   giwri-tauri-screenshots-pr-* desktop screenshot bundles
#   armillary-stress-*-*         benchmark reports/videos
#
# Everything else is preserved. Dry-run is the default.
#
# Usage:
#   GITHUB_REPOSITORY=owner/repo GH_TOKEN=... ./scripts/sweep-actions-artifacts.sh
#   GITHUB_REPOSITORY=owner/repo GH_TOKEN=... ./scripts/sweep-actions-artifacts.sh --apply

set -euo pipefail

mode="dry-run"
case "${1:-}" in
  "") ;;
  --apply) mode="apply" ;;
  *)
    echo "usage: $0 [--apply]" >&2
    exit 2
    ;;
esac

: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY must be set}"

tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT
inventory="$tmpdir/artifacts.tsv"
pr_states="$tmpdir/pr-states.tsv"

# Snapshot both inputs before deleting anything so classification is stable for
# the whole sweep. Expired artifacts are already outside current storage and
# are therefore ignored.
gh api --paginate "repos/${GITHUB_REPOSITORY}/actions/artifacts?per_page=100" \
  --jq '.artifacts[]
        | select(.expired == false)
        | [.id, .name, .size_in_bytes, .created_at, (.workflow_run.head_branch // "")]
        | @tsv' \
  | sort -t $'\t' -k4,4r > "$inventory"

# Pull state lets the sweep distinguish a real PR number embedded in an artifact
# name from the workflow-run id used by manual armillary dispatches.
gh api --paginate "repos/${GITHUB_REPOSITORY}/pulls?state=all&per_page=100" \
  --jq '.[] | [.number, .state] | @tsv' > "$pr_states"

declare -A seen_slots=()
delete_count=0
delete_bytes=0
keep_count=0
keep_bytes=0
failures=0

pr_state() {
  local number="$1"
  awk -F $'\t' -v n="$number" '$1 == n { print $2; exit }' "$pr_states"
}

keep() {
  local id="$1" name="$2" size="$3" why="$4"
  keep_count=$((keep_count + 1))
  keep_bytes=$((keep_bytes + size))
  printf 'KEEP   %s\t%s\t%s bytes\t%s\n' "$id" "$name" "$size" "$why"
}

remove() {
  local id="$1" name="$2" size="$3" why="$4"
  delete_count=$((delete_count + 1))
  delete_bytes=$((delete_bytes + size))
  if [ "$mode" = "dry-run" ]; then
    printf 'DELETE? %s\t%s\t%s bytes\t%s\n' "$id" "$name" "$size" "$why"
    return
  fi

  printf 'DELETE  %s\t%s\t%s bytes\t%s\n' "$id" "$name" "$size" "$why"
  if ! gh api -X DELETE "repos/${GITHUB_REPOSITORY}/actions/artifacts/${id}" >/dev/null; then
    echo "::warning title=Artifact sweep delete failed::Could not delete ${name} (${id})."
    failures=$((failures + 1))
  fi
}

while IFS=$'\t' read -r artifact_id name size created branch; do
  [ -n "$artifact_id" ] || continue

  case "$name" in
    giwri-deb-*)
      # Versioned release branches and tags are durable release evidence.
      # release/latest is explicitly the rolling development channel.
      case "$branch" in
        release/latest) ;;
        release/*|v[0-9]*)
          keep "$artifact_id" "$name" "$size" "versioned release ($branch)"
          continue
          ;;
      esac

      slot="package:$name"
      if [ -z "${seen_slots[$slot]:-}" ]; then
        seen_slots["$slot"]=1
        keep "$artifact_id" "$name" "$size" "newest development package"
      else
        remove "$artifact_id" "$name" "$size" "superseded development package"
      fi
      ;;

    giwri-tauri-screenshots-pr-*)
      pr="${name#giwri-tauri-screenshots-pr-}"
      state="$(pr_state "$pr")"
      if [ "$state" = "closed" ]; then
        remove "$artifact_id" "$name" "$size" "screenshot from closed PR #$pr"
      elif [ "$state" = "open" ]; then
        slot="screenshot:$name"
        if [ -z "${seen_slots[$slot]:-}" ]; then
          seen_slots["$slot"]=1
          keep "$artifact_id" "$name" "$size" "newest screenshot for open PR #$pr"
        else
          remove "$artifact_id" "$name" "$size" "superseded screenshot for open PR #$pr"
        fi
      else
        # Unknown naming/state is not a licence to delete.
        keep "$artifact_id" "$name" "$size" "unresolved PR state; fail-safe preserve"
      fi
      ;;

    armillary-stress-*)
      if [[ "$name" =~ ^armillary-stress-([0-9]+)-(hardware|software)$ ]]; then
        scope="${BASH_REMATCH[1]}"
        renderer="${BASH_REMATCH[2]}"
        state="$(pr_state "$scope")"

        if [ "$state" = "closed" ]; then
          remove "$artifact_id" "$name" "$size" "benchmark from closed PR #$scope"
        elif [ "$state" = "open" ]; then
          slot="armillary-pr:$name"
          if [ -z "${seen_slots[$slot]:-}" ]; then
            seen_slots["$slot"]=1
            keep "$artifact_id" "$name" "$size" "newest $renderer benchmark for open PR #$scope"
          else
            remove "$artifact_id" "$name" "$size" "superseded $renderer benchmark for open PR #$scope"
          fi
        else
          # Manual dispatches use the workflow run id where a PR number normally
          # appears. Keep only the newest manual artifact for each renderer.
          slot="armillary-manual:$renderer"
          if [ -z "${seen_slots[$slot]:-}" ]; then
            seen_slots["$slot"]=1
            keep "$artifact_id" "$name" "$size" "newest manual $renderer benchmark"
          else
            remove "$artifact_id" "$name" "$size" "superseded manual $renderer benchmark"
          fi
        fi
      else
        keep "$artifact_id" "$name" "$size" "unrecognized armillary artifact name; fail-safe preserve"
      fi
      ;;

    *)
      keep "$artifact_id" "$name" "$size" "outside one-time sweep families"
      ;;
  esac
done < "$inventory"

echo
printf 'Sweep mode: %s\n' "$mode"
printf 'Keep:       %d artifact(s), %d bytes\n' "$keep_count" "$keep_bytes"
printf 'Delete:     %d artifact(s), %d bytes\n' "$delete_count" "$delete_bytes"

if [ "$mode" = "apply" ]; then
  printf 'Failures:   %d\n' "$failures"
  if [ "$failures" -ne 0 ]; then
    exit 1
  fi
fi
