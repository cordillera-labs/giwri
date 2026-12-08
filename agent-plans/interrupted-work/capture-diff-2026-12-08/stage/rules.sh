#!/usr/bin/env bash
set -euo pipefail
export GIT_DIR=/tmp/giwri-diff-stage/validation.git
export GIT_WORK_TREE=/out/work
export GIWRI_REPO_ROOT=/out/work
rm -f "$GIT_DIR/index"
placeholder=$(git hash-object -w --stdin </dev/null)
# Only index path names. The checks read the actual workspace sources.
rg --files -0 crates docs agent-plans examples | while IFS= read -r -d '' path; do
    printf '100644 %s\t%s\0' "$placeholder" "$path"
done | git update-index -z --index-info
for path in ./*.md; do printf '100644 %s\t%s\0' "$placeholder" "${path#./}"; done | git update-index -z --index-info
bash scripts/rules-check.sh
