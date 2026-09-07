#!/usr/bin/env bash
set -euo pipefail

# The fast head of scripts/check.sh, and what .githooks/pre-commit runs:
# repository rules, the duplication check (with its witness), and formatting.
# Whole-tree checks, so both sides of a clone are seen, which means the
# WORKING TREE is judged, not the index: a partially staged change is judged
# against files it does not include. No cargo build, so it costs seconds;
# `--no-verify` is the documented bypass, and CI is the authority
# regardless (docs/engineering-rules.md).
#
# Usage:
#   scripts/pre-commit.sh         checks, plus the witnesses the change obliges
#   scripts/pre-commit.sh --all   checks, plus every witness (what the gate runs)

# Git exports its own repository variables to hooks, and they outrank `git -C`
# on every nested invocation. In a linked worktree GIT_DIR and GIT_INDEX_FILE
# arrive as ABSOLUTE paths, so the scratch repositories the witness harnesses
# build would write their `git add` into the developer's real index instead of
# the fixture's — after which the harness passes, the hook passes, and git
# records a tree nobody wrote. Nothing below wants to inherit the invoking
# repository, so the variables are dropped before anything runs.
# scripts/pre-commit.test.sh holds the witness.
unset GIT_INDEX_FILE GIT_DIR GIT_WORK_TREE GIT_OBJECT_DIRECTORY GIT_PREFIX

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# shellcheck source=lib/pre-commit-witnesses.sh
. ./scripts/lib/pre-commit-witnesses.sh

run_all_witnesses=false
if [[ "${1:-}" == '--all' ]]; then
    run_all_witnesses=true
fi

# The working tree against HEAD, which is what these checks judge, plus files
# git does not track yet — a witness arriving as a new file still obliges the
# harness it belongs to. A checkout with no HEAD to compare against (the first
# root recording) falls back to running every witness rather than none.
changed_paths() {
    if ! git rev-parse --verify --quiet HEAD >/dev/null; then
        return 1
    fi
    git diff --name-only HEAD --
    git ls-files --others --exclude-standard
}

witnesses=()
if [[ "${run_all_witnesses}" == true ]]; then
    witnesses=(alias-check.test.sh rules-check.test.sh duplication.test.sh)
elif paths="$(changed_paths)"; then
    # Word splitting on newlines only: repository paths may contain spaces.
    mapfile -t path_list <<< "${paths}"
    mapfile -t witnesses < <(witnesses_for "${path_list[@]}")
else
    witnesses=(alias-check.test.sh rules-check.test.sh duplication.test.sh)
fi

for witness in "${witnesses[@]}"; do
    [[ -n "${witness}" ]] || continue
    bash "./scripts/${witness}"
done

bash ./scripts/rules-check.sh
bash ./scripts/duplication.sh
cargo fmt --all --check
