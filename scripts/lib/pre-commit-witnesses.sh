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
    printf '%s\n' alias-check.test.sh schema-literals.test.py rules-check.test.sh \
        duplication.test.sh node-supply-chain.test.sh desktop-check.test.sh
}

# Runs one witness harness by name, from the repository root, with the
# interpreter its extension names.
run_witness() {
    case "$1" in
        *.py) python3 -I "./scripts/$1" ;;
        *) bash "./scripts/$1" ;;
    esac
}

# Prints, one per line and without repeats, the witness scripts obliged by the
# changed paths given as arguments. Paths are repository-relative.
witnesses_for() {
    local path
    local -a obliged=()

    for path in "$@"; do
        case "${path}" in
            scripts/pre-commit.sh | scripts/pre-commit.test.sh | scripts/lib/pre-commit-witnesses.sh)
                obliged+=(alias-check.test.sh schema-literals.test.py rules-check.test.sh
                    duplication.test.sh node-supply-chain.test.sh desktop-check.test.sh
                    pre-commit.test.sh)
                ;;
            scripts/alias-check.py | scripts/alias-check.test.sh)
                obliged+=(alias-check.test.sh)
                ;;
            scripts/rules-check.sh | scripts/rules-check.test.sh)
                obliged+=(rules-check.test.sh)
                ;;
            # rules-check.sh runs schema-literals.py check, so the script and
            # its keep list are subjects of the rules witness as well as their own.
            scripts/schema-literals.py | scripts/schema-literals.keep | scripts/schema-literals.test.py)
                obliged+=(schema-literals.test.py rules-check.test.sh)
                ;;
            # duplication.test.sh asserts the shape of the gate script itself —
            # that the hook is its first stage — and desktop-check.test.sh
            # asserts the gate still ends with the desktop leg, so check.sh is
            # a subject of both even though it is part of neither checker.
            scripts/check.sh)
                obliged+=(duplication.test.sh desktop-check.test.sh)
                ;;
            # The node graph's own gate and the desktop application's gate.
            # package.json is a subject of both: it carries the exact jscpd pin
            # the duplication scan reads and the packageManager pin the
            # supply-chain gate asserts.
            package.json)
                obliged+=(duplication.test.sh node-supply-chain.test.sh)
                ;;
            pnpm-lock.yaml | pnpm-workspace.yaml | scripts/node-supply-chain.sh | \
                scripts/node-supply-chain.test.sh)
                obliged+=(node-supply-chain.test.sh)
                ;;
            scripts/desktop-check.sh | scripts/desktop-check.test.sh)
                obliged+=(desktop-check.test.sh)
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
