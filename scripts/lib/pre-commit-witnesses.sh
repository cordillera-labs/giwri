#!/usr/bin/env bash

# Which witness harnesses a change obliges, and nothing else. Sourced by
# scripts/pre-commit.sh; driven directly by scripts/pre-commit.test.sh.
#
# A witness harness exists because a repository-rule guard that silently stops
# recognizing its target is worse than no guard (docs/engineering-rules.md).
# That risk arrives only when the guard itself is edited, so the hook runs a
# harness when its subject has changed. The checks themselves — the ones that
# judge the working tree — are never conditional, and CI runs every harness
# unconditionally (.github/workflows/ci.yml), so this narrows what a revision
# waits for, not what the repository is held to.
#
# Editing the hook body or this mapping obliges every harness: neither file has
# a subject narrower than "the selection is still right".

# Every witness harness the hook knows, in run order. One list, so --all, the
# --witness name check, and the mapping below cannot drift apart.
#
# scripts/pre-commit.test.sh is deliberately absent: it invokes the hook itself,
# so a mode that ran it would re-enter this script. The mapping may still oblige
# it, and the hook's argument parsing bounds that at one nested call.
all_witnesses() {
    printf '%s\n' alias-check.test.sh rules-check.test.sh duplication.test.sh
}

# Prints, one per line and without repeats, the witness scripts obliged by the
# changed paths given as arguments. Paths are repository-relative.
witnesses_for() {
    local path
    local -a obliged=()

    for path in "$@"; do
        case "${path}" in
            scripts/pre-commit.sh | scripts/pre-commit.test.sh | scripts/lib/pre-commit-witnesses.sh)
                obliged+=(alias-check.test.sh rules-check.test.sh duplication.test.sh pre-commit.test.sh)
                ;;
            scripts/alias-check.py | scripts/alias-check.test.sh)
                obliged+=(alias-check.test.sh)
                ;;
            scripts/rules-check.sh | scripts/rules-check.test.sh)
                obliged+=(rules-check.test.sh)
                ;;
            # duplication.test.sh asserts the shape of the gate script itself —
            # that the hook is its first stage — so check.sh is one of its
            # subjects even though it is not part of the duplication checker.
            scripts/check.sh)
                obliged+=(duplication.test.sh)
                ;;
            scripts/duplication.sh | scripts/duplication.test.sh | scripts/duplication-judge.py | \
                scripts/duplication-baseline.json | scripts/lib/duplication-scan.sh)
                obliged+=(duplication.test.sh)
                ;;
        esac
    done

    if (( ${#obliged[@]} == 0 )); then
        return 0
    fi

    printf '%s\n' "${obliged[@]}" | LC_ALL=C sort -u
}
