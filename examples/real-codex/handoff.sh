#!/usr/bin/env bash
# handoff.sh <original> <work> <out> [report]...
#
# Saves a change that was not delivered: <out>/change.patch, which `git apply`
# puts on top of <original>, and <out>/feedback.txt, the end of each report
# that exists. The feedback fits the Ritual's `feedback` argument.
set -euo pipefail
original=$1 work=$2 out=$3
shift 3
mkdir -p "$out"
repo=$(mktemp -d)
trap 'chmod -R u+w "$repo"; rm -rf "$repo"' EXIT
export HOME=$repo GIT_CONFIG_NOSYSTEM=1 GIT_DIR=$repo/git
git init --quiet --bare "$GIT_DIR"
# Every captured file belongs to the change, whatever the project ignores.
GIT_WORK_TREE=$original git add --all --force
tree=$(git write-tree)
GIT_WORK_TREE=$work git add --all --force
git diff --cached --binary "$tree" > "$out"/change.patch
: > "$out"/feedback.txt
for report in "$@"; do
  [ -f "$report" ] || continue
  printf '===== %s =====\n' "${report##*/}"
  tail -c 30000 "$report"
  printf '\n'
done >> "$out"/feedback.txt
