#!/usr/bin/env bash
set -euo pipefail

repo_root="${GIWRI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"
violations=()

while IFS= read -r -d '' path; do
    in_src=false
    IFS='/' read -r -a components <<< "${path}"

    for component in "${components[@]}"; do
        if [[ "${component}" == "src" ]]; then
            in_src=true
            continue
        fi
        if [[ "${in_src}" != true ]]; then
            continue
        fi

        # Strip all extensions so utils.rs, utils.test.rs, etc. are equivalent.
        stem="${component%%.*}"
        case "${stem}" in
            util|utils|helper|helpers)
                violations+=("${path}: generic module component '${stem}' is forbidden")
                break
                ;;
        esac
    done
done < <(git -C "${repo_root}" ls-files -z -- 'crates/*/src/**')

# `commit` is intentionally not GIWRI vocabulary. Preserve names immutable
# value durability; Record names authoritative historical facts. Allow only
# ordinary English "commitment(s)" and Git's literal pre-commit hook name.
while IFS= read -r occurrence; do
    [[ -z "${occurrence}" ]] && continue
    violations+=("${occurrence}: deprecated VCS-derived commit terminology; use Preserve or Record")
done < <(
    git -C "${repo_root}" grep -n -i 'commit' -- \
        'README.md' 'DEFERRED.md' 'docs/*.md' 'crates/**/*.rs' \
        'scripts/*.sh' ':!scripts/architecture-check.sh' 2>/dev/null \
    | grep -viE 'commitments?|pre-commit' \
    || true
)

if (( ${#violations[@]} > 0 )); then
    printf 'GIWRI architecture check failed:\n' >&2
    for violation in "${violations[@]}"; do
        printf '  - %s\n' "${violation}" >&2
    done
    printf '\nEvery module name must state its responsibility, and GIWRI persistence terminology must distinguish Preserve from Record.\n' >&2
    exit 1
fi

printf 'GIWRI architecture check passed.\n'
