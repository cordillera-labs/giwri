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
    git -C "${repo_root}" grep -n -i "${legacy_vcs_verb}" -- \
        'README.md' 'DEFERRED.md' 'docs/*.md' 'crates/**/*.rs' \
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

# GIWRI's Rust unit tests live in the same file as the code they exercise, and
# `git grep` has no notion of test code. A rule about production code that also
# fired inside a test module would be either wrong or unenforceable, so the two
# rules below read a file's *production region*: every line above its first
# top-level `#[cfg(test)]`. A file with no test module is production
# throughout — except one that is nothing but a test module, which by
# convention is named `tests.rs` or sits under a `tests/` directory.
#
# The region is printed as `line:text`, so a violation names its line exactly
# the way `git grep -n` does.
is_production_file() {
    case "$1" in
        tests.rs | */tests.rs) return 1 ;;
        */tests/*) return 1 ;;
    esac
    return 0
}

production_region() {
    [[ -f "$1" ]] || return 0
    awk 'index($0, "#[cfg(test)]") == 1 { exit } { print NR ":" $0 }' "$1"
}

# The authored grammar has one home, `crates/giwri-definition/src/grammar/`.
# A parser that spells an authored key at the read site is a second definition
# of that key, and the one nobody thinks to update when the surface moves —
# which is how the `giwri init` template came to offer a `[rituals.build]`
# table the parser reads as `[ritual.<alias>]`. `TableReader::optional` and
# `required` therefore take a named constant, never a string literal,
# everywhere outside the grammar module itself.
#
# Only the read position is scanned. A bare scan for the key *names* is not
# attempted: `name`, `path`, and `source` are ordinary words, and such a scan
# would either miss or drown.
while IFS= read -r -d '' path; do
    case "${path}" in
        crates/giwri-definition/src/grammar/*) continue ;;
        crates/giwri-definition/src/*.rs | crates/giwri-definition/src/*/*.rs) ;;
        *) continue ;;
    esac
    is_production_file "${path}" || continue
    while IFS= read -r occurrence; do
        [[ -z "${occurrence}" ]] && continue
        violations+=("${path}:${occurrence%%:*}: authored key spelled at the read site; import it from giwri_definition::grammar")
    done < <(
        production_region "${repo_root}/${path}" \
            | grep -E '\.(optional|required)\("' \
            || true
    )
done < <(git -C "${repo_root}" ls-files -z -- 'crates/*/src/**')

# The project manifest's file name is a document fact with one home,
# `grammar::documents::PROJECT_MANIFEST`: project resolution finds a root by
# it, `init` writes it, and refusals name it. Prose may spell it — it is named
# in doc comments all over the tree — so line comments are masked before the
# scan and only what survives is code.
manifest_name="giwri.toml"
while IFS= read -r -d '' path; do
    case "${path}" in
        crates/giwri-definition/src/grammar/*) continue ;;
        *.rs) ;;
        *) continue ;;
    esac
    is_production_file "${path}" || continue
    while IFS= read -r occurrence; do
        [[ -z "${occurrence}" ]] && continue
        violations+=("${path}:${occurrence%%:*}: the project manifest name is spelled in code; import giwri_definition::grammar::documents::PROJECT_MANIFEST")
    done < <(
        production_region "${repo_root}/${path}" \
            | sed -E 's@//.*$@@' \
            | grep -F "${manifest_name}" \
            || true
    )
done < <(git -C "${repo_root}" ls-files -z -- 'crates/*/src/**')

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
    printf '\nEvery module name must state its responsibility, GIWRI persistence terminology must distinguish Preserve from Record, and the authored grammar has one home.\n' >&2
    exit 1
fi

printf 'GIWRI repository rules check passed.\n'
