#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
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

# The traditional VCS persistence verb is intentionally not GIWRI vocabulary.
# Preserve names immutable value durability; Record names authoritative facts.
# Allow ordinary English "commitment(s)" and Git's literal hook name only.
#
# Narrow exemption: some third-party storage backends (e.g. redb, rusqlite)
# spell their own transaction-finalization API with this verb. A line is
# exempt only when the verb appears as a mechanically-recognizable third-party
# API identifier: a `.<verb>(` method call, or the uppercase SQL keyword form
# of the verb inside a double-quoted string literal. This does not exempt any
# path or file wholesale, and ordinary GIWRI prose using the verb still fails.
#
# Every exemption masks only the permitted lexical occurrence and then scans
# the residue of the same line, so an allowed spelling can never suppress a
# second, prohibited use beside it. A line filter would drop the whole line
# and silently stop recognizing its target, which is worse than no guard.
legacy_vcs_verb="com""mit"
legacy_vcs_verb_upper="${legacy_vcs_verb^^}"
while IFS= read -r occurrence; do
    [[ -z "${occurrence}" ]] && continue
    violations+=("${occurrence}: deprecated VCS-derived persistence terminology; use Preserve or Record")
done < <(
    # docs/*.md is kept as-is, not widened to docs/**/*.md: the default git
    # pathspec's `*` already crosses `/` (wildmatch without WM_PATHNAME), so
    # docs/*.md already reaches any docs/<sub>/x.md, and the `**` spelling
    # would need `:(glob)` to mean what it looks like -- without that magic it
    # matches none of this repository's docs (an empty `git ls-files --
    # 'docs/**/*.md'`), which would silently turn the scan off. CLAUDE.md and
    # FUTURE_SCALING_CONCERNS.md are docs too (the CI docs-only fast-path
    # plan's classifier treats them as such) and are added explicitly because
    # neither is under docs/. agent-plans/** stays out on purpose: plans quote
    # the tools they discuss, including this banned verb, and a plan cannot
    # change any code check's inputs.
    git -C "${repo_root}" grep -n -i "${legacy_vcs_verb}" -- \
        'README.md' 'DEFERRED.md' 'CLAUDE.md' 'FUTURE_SCALING_CONCERNS.md' \
        'docs/*.md' 'crates/**/*.rs' \
        'scripts/*.sh' ':!scripts/rules-check.sh' \
        ':!docs/git-interoperability-and-lifecycle-hooks.md' 2>/dev/null \
    | sed -E \
        -e "s/${legacy_vcs_verb}ments?/<exempt-word>/gI" \
        -e "s/pre-${legacy_vcs_verb}/<exempt-hook>/gI" \
        -e "s/\.${legacy_vcs_verb}\(/.<exempt-method>(/gI" \
        -e ":sql" \
        -e "s/(\"[^\"]*)\\<${legacy_vcs_verb_upper}\\>([^\"]*\")/\1<exempt-sql>\2/" \
        -e "t sql" \
    | grep -i "${legacy_vcs_verb}" \
    || true
)

# The platform crate is declared twice in the workspace manifest on purpose:
# `giwri-exec` is the generic executor and its vocabulary rule keeps its
# sources clear of every provider ecosystem's physical model, which the
# platform crate's name collides with, so that one crate names it `posix`.
# Cargo cannot inherit a workspace dependency under a different key, so the
# second name has to be a second declaration — and two declarations of one
# package can drift apart in version, or resolve from a different source
# entirely, without anything noticing. Features cannot: Cargo unions them
# across the two edges because it is one package. The invariant enforced here
# is therefore exactly the one Cargo does not: both declarations name the same
# package, at the same version, from crates.io.
#
# scripts/alias-check.py owns the actual parsing, with a real TOML reader
# (stdlib `tomllib`) rather than a line-oriented scan: a scanner anchored to
# specific formatting cannot tell a `[workspace.dependencies]` declaration
# from a same-named key in an unrelated table, or a brace inside a comment or
# string from one that closes a table.
manifest="${repo_root}/Cargo.toml"
if [[ -f "${manifest}" ]]; then
    while IFS= read -r violation; do
        [[ -z "${violation}" ]] && continue
        violations+=("${violation}")
    done < <(python3 "${script_dir}/alias-check.py" "${manifest}" || true)
fi

if (( ${#violations[@]} > 0 )); then
    printf 'GIWRI repository rules check failed:\n' >&2
    for violation in "${violations[@]}"; do
        printf '  - %s\n' "${violation}" >&2
    done
    printf '\nEvery module name must state its responsibility, and GIWRI persistence terminology must distinguish Preserve from Record.\n' >&2
    exit 1
fi

printf 'GIWRI repository rules check passed.\n'
