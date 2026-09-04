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
        'scripts/*.sh' ':!scripts/architecture-check.sh' \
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
# package can drift apart in version without anything noticing. Features
# cannot: Cargo unions them across the two edges because it is one package.
# The invariant enforced here is therefore exactly the one Cargo does not:
# both declarations name the same package at the same version.
manifest="${repo_root}/Cargo.toml"
canonical_block=""
alias_block=""
if [[ -f "${manifest}" ]]; then
    # A declaration may span multiple lines (e.g. a `features = [...]` array
    # broken across lines, or the whole table written one field per line), so
    # this reads from the `key = {` line through the first line that closes
    # it with `}`, inclusive, rather than trusting one line to hold the whole
    # table the way a single `grep -m1` does.
    block() {
        awk -v key="$1" '
            !found && $0 ~ ("^" key " = \\{") { found = 1 }
            found { print; if ($0 ~ /\}/) exit }
        ' "${manifest}"
    }
    canonical_block="$(block nix)"
    alias_block="$(block posix)"
fi
if [[ -f "${manifest}" ]]; then
    field() { printf '%s' "$2" | tr '\n' ' ' | sed -n "s/.*$1 = \"\\([^\"]*\\)\".*/\\1/p"; }
    if [[ -z "${canonical_block}" ]]; then
        violations+=("Cargo.toml: the canonical 'nix' workspace dependency is missing its declaration")
    fi
    if [[ -z "${alias_block}" ]]; then
        violations+=("Cargo.toml: the 'posix' workspace dependency alias is missing its declaration")
    fi
    if [[ -n "${canonical_block}" && -n "${alias_block}" ]]; then
        canonical_version="$(field version "${canonical_block}")"
        alias_version="$(field version "${alias_block}")"
        alias_package="$(field package "${alias_block}")"
        # The canonical key has no reason to redirect its own package, but
        # nothing stops it from spelling one: `package =` is valid on any
        # workspace dependency, including one whose key already names the
        # package. Left unchecked, that redirection changes what the `nix`
        # key resolves to while the alias's own package/version comparison
        # still lines up against it, so the drift the alias-package check
        # exists to catch would slip through on the canonical side instead.
        canonical_package="$(field package "${canonical_block}")"
        if [[ -n "${canonical_package}" && "${canonical_package}" != "nix" ]]; then
            violations+=("Cargo.toml: the canonical 'nix' workspace dependency must resolve to package 'nix', not '${canonical_package}'")
        fi
        if [[ "${alias_package}" != "nix" ]]; then
            violations+=("Cargo.toml: the 'posix' workspace dependency must stay an alias of the 'nix' package, not '${alias_package:-none}'")
        fi
        if [[ -z "${canonical_version}" || "${canonical_version}" != "${alias_version}" ]]; then
            violations+=("Cargo.toml: 'nix' (${canonical_version:-absent}) and its 'posix' alias (${alias_version:-absent}) must name one version")
        fi
    fi
fi

if (( ${#violations[@]} > 0 )); then
    printf 'GIWRI architecture check failed:\n' >&2
    for violation in "${violations[@]}"; do
        printf '  - %s\n' "${violation}" >&2
    done
    printf '\nEvery module name must state its responsibility, and GIWRI persistence terminology must distinguish Preserve from Record.\n' >&2
    exit 1
fi

printf 'GIWRI architecture check passed.\n'
