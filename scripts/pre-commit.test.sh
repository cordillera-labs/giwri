#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/pre-commit.sh — the hook body. Two properties, and
# both are about the hook not being trusted blindly:
#
#   * ENVIRONMENT ISOLATION. Git exports GIT_INDEX_FILE, GIT_DIR and
#     GIT_WORK_TREE to its hooks. In a normal clone GIT_INDEX_FILE is the
#     relative `.git/index`; in a LINKED WORKTREE it is an absolute path to
#     that worktree's real index. The witness harnesses the hook runs build
#     scratch repositories and run `git add` inside them, and an inherited
#     GIT_INDEX_FILE outranks `git -C`, so those nested writes land in the
#     developer's index instead of the fixture's — after which the hook passes
#     and git records a tree nobody wrote. The hook must therefore leave git's
#     own variables behind before running anything.
#   * WITNESS SELECTION. The harnesses cost far more than the checks they
#     guard, and they can only catch a checker that has stopped recognizing its
#     target, so the hook runs each one when its subject has changed and CI
#     runs them all unconditionally. The mapping is a pure function of the
#     changed paths, driven directly here.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

failures=0

fail() {
    printf 'pre-commit test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

# --- environment isolation -------------------------------------------------
#
# Stands in for the developer's worktree: a repository whose index lists
# exactly one file. The hook is invoked with git's variables pointing at it,
# the way git points them at a linked worktree, and must not disturb it.
#
# The pair below is what git actually exports, measured rather than assumed: a
# linked worktree's hook gets GIT_DIR and GIT_INDEX_FILE as ABSOLUTE paths and
# no GIT_WORK_TREE, while a normal clone's hook gets only a relative
# GIT_INDEX_FILE (`.git/index`), which a nested `git -C` resolves against its
# own directory and so cannot escape the fixture. The absolute pair is the
# dangerous shape, and it is the one reproduced here.

outer="${tmp_dir}/outer"
mkdir -p "${outer}"
git init -q "${outer}"
git -C "${outer}" config user.email test@example.invalid
git -C "${outer}" config user.name 'GIWRI rule challenge'
printf 'authored by the developer\n' > "${outer}/authored.txt"
git -C "${outer}" add authored.txt

index_before="$(git -C "${outer}" ls-files)"
if [[ "${index_before}" != 'authored.txt' ]]; then
    fail "fixture index did not start as expected: ${index_before}"
fi

# --all so the harnesses actually run: they are what performs the nested git
# writes, and a run that selected none of them would witness nothing.
if ! GIT_DIR="${outer}/.git" \
     GIT_INDEX_FILE="${outer}/.git/index" \
     bash "${script_dir}/pre-commit.sh" --all >/dev/null 2>&1; then
    fail 'the hook did not pass on the current tree with git variables inherited'
fi

index_after="$(git -C "${outer}" ls-files)"
if [[ "${index_after}" != 'authored.txt' ]]; then
    fail "the hook wrote to an inherited GIT_INDEX_FILE; index became: ${index_after}"
fi

# --- witness selection -----------------------------------------------------

# shellcheck source=lib/pre-commit-witnesses.sh
. "${script_dir}/lib/pre-commit-witnesses.sh"

# Asserts the exact set, sorted, so a mapping that quietly widens to everything
# fails here rather than passing by accident.
expect_witnesses() {
    local description="$1"
    local expected="$2"
    shift 2
    local actual
    actual="$(witnesses_for "$@" | LC_ALL=C sort | tr '\n' ' ')"
    actual="${actual% }"
    if [[ "${actual}" != "${expected}" ]]; then
        fail "${description}: expected '${expected}', got '${actual}'"
    fi
}

expect_witnesses 'a production source change needs no witness' \
    '' crates/giwri-exec/src/waking.rs
expect_witnesses 'a docs change needs no witness' \
    '' docs/engineering-rules.md
expect_witnesses 'the duplication judge pulls its own witness only' \
    'duplication.test.sh' scripts/duplication-judge.py
expect_witnesses 'the duplication scan wrapper pulls its witness' \
    'duplication.test.sh' scripts/duplication.sh
expect_witnesses 'the shared scan library pulls the duplication witness' \
    'duplication.test.sh' scripts/lib/duplication-scan.sh
expect_witnesses 'the baseline pulls the duplication witness' \
    'duplication.test.sh' scripts/duplication-baseline.json
expect_witnesses 'editing a witness runs that witness' \
    'duplication.test.sh' scripts/duplication.test.sh
expect_witnesses 'the rules checker pulls its own witness only' \
    'rules-check.test.sh' scripts/rules-check.sh
expect_witnesses 'the alias checker pulls its own witness only' \
    'alias-check.test.sh' scripts/alias-check.py
expect_witnesses 'the hook body pulls every witness, including its own' \
    'alias-check.test.sh duplication.test.sh pre-commit.test.sh rules-check.test.sh' \
    scripts/pre-commit.sh
expect_witnesses 'the selection library pulls every witness, including its own' \
    'alias-check.test.sh duplication.test.sh pre-commit.test.sh rules-check.test.sh' \
    scripts/lib/pre-commit-witnesses.sh
expect_witnesses 'several changed paths union their witnesses without repeating' \
    'duplication.test.sh rules-check.test.sh' \
    scripts/rules-check.sh scripts/duplication.sh scripts/duplication-judge.py
expect_witnesses 'no changed paths at all needs no witness' ''

if (( failures > 0 )); then
    printf '%d pre-commit witness test(s) failed.\n' "${failures}" >&2
    exit 1
fi

printf 'pre-commit witness tests passed.\n'
