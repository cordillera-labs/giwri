#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="${GIWRI_REPO_ROOT:-$(git rev-parse --show-toplevel)}"
violations=()

# shellcheck source=lib/docs-paths.sh
source "${script_dir}/lib/docs-paths.sh"

# A crate directory name is checked against the same generic-attractor list
# as a module component. The crate stem drops only a leading "giwri-": a
# crate named plain "giwri-core" or "giwri-manager" is exactly the kind of
# vague name that misleads people into treating it as a dumping ground, same
# as a module named "core.rs" would.
while IFS= read -r -d '' path; do
    crate_dir="${path%/Cargo.toml}"
    crate_stem="${crate_dir#crates/}"
    crate_stem="${crate_stem#giwri-}"
    case "${crate_stem}" in
        util|utils|helper|helpers|core|common|misc|shared|base|manager|handler)
            violations+=("${crate_dir}: generic crate name '${crate_stem}' is forbidden")
            ;;
    esac
done < <(git -C "${repo_root}" ls-files -z -- 'crates/*/Cargo.toml')

# `giwri-threshold` is the crate that owns the operating-system boundary, and
# the two dylint rules that forbid process operations elsewhere identify it by
# the name it compiles under. A crate name is something a package author
# chooses, so any member could set `[lib] name = "giwri_threshold"` and suspend
# both rules over all of its code — from a manifest line no reviewer opens.
# Cargo notices the output-filename collision and warns; warning is all it does.
#
# This does not make the name unclaimable, and is not trying to: an author who
# means to opt out can write the inner `#[cfg_attr(dylint_lib = ..., allow(..))]`
# the repository already accepts, in the file being read. What it stops is the
# quiet version.
while IFS= read -r -d '' path; do
    if [[ "${path}" == "crates/giwri-threshold/Cargo.toml" ]]; then
        continue
    fi
    # Both TOML spellings of the same string: cargo's parser accepts a literal
    # string exactly as it accepts a basic one, so a guard that read only the
    # double-quoted form would be evaded by a manifest that is in no way
    # unusual — which is the quiet adoption this exists to refuse.
    if grep -Eq "^[[:space:]]*name[[:space:]]*=[[:space:]]*['\"]giwri_threshold['\"]" \
        "${repo_root}/${path}"; then
        violations+=("${path}: only crates/giwri-threshold may compile as \
'giwri_threshold'; that name suspends the dylint boundary rules")
    fi
done < <(git -C "${repo_root}" ls-files -z -- 'crates/*/Cargo.toml')

# Four crates carry a written charter, and each may name only the GIWRI crates
# that charter allows. `giwri-domain` and `giwri-threshold` may name none;
# `giwri-grammar` may name `giwri-domain`; `giwri-ritual` may name both crates
# beneath it. Whether any other crate should carry a row is a later question:
# a layering rule over a crate whose responsibility nobody has written down
# would be a guess enforced as a law.
#
# `giwri-threshold` is the oldest row. Its whole position depends on depending
# on no GIWRI crate at all — "beside `giwri-domain`, not beneath it" — which is
# also what lets `scripts/portable-check.sh` reach it cheaply through
# `giwri-sandbox`. It is also the property its position invites an author to
# spend: the crate sits beneath every consumer, so a GIWRI type is always
# within one manifest line of it, and the crate becomes the dumping ground its
# documentation says it must not be. A `dev-dependencies` edge is no weaker: a
# test that needs GIWRI vocabulary is a test whose subject belongs in the crate
# that owns the vocabulary.
#
# The other three rows cannot be caught the way `giwri-domain`'s purity is.
# `portable-check.sh` refuses a pure crate that depends on an impure one by
# compiling it for a foreign target — but all three of these are pure, so
# `giwri-domain` depending on `giwri-grammar` would cross-compile perfectly
# cleanly. Only a manifest check can refuse it.
#
# Parsed with a real TOML reader for `alias-check.py`'s reason: these manifests
# name GIWRI crates in their prose, and a line-oriented scan would either fail
# on the comments or be written narrowly enough to miss the declaration it
# exists to catch.
#
# scripts/crate-dependency-check.py owns the actual parsing — including
# resolving a `workspace = true` dependency through the workspace root
# manifest's own `[workspace.dependencies]` table, the indirection a purely
# member-local reading of a manifest would miss. That script always exits 0
# and prints one line per violation, including a violation line when a
# manifest it was given cannot be read or parsed, so that "no output" and
# "the invariant was actually evaluated and found clean" are never
# indistinguishable here. Its exit status is still checked explicitly, rather
# than folded into `|| true` on a process substitution: under `set -e`, a
# nonzero exit from a command substituted via `<(...)` does not by itself
# abort the script, so only an explicit check turns an unexpected crash in
# the checker itself into a failure of this script, instead of silently
# passing with the invariant unevaluated.
crates_directory="${repo_root}/crates"
if [[ -d "${crates_directory}" ]]; then
    set +e
    layering_output="$(python3 "${script_dir}/crate-dependency-check.py" \
        "${crates_directory}" "${repo_root}/Cargo.toml")"
    layering_status=$?
    set -e
    if (( layering_status != 0 )); then
        printf 'rules-check.sh: crate-dependency-check.py exited %d unexpectedly:\n%s\n' \
            "${layering_status}" "${layering_output}" >&2
        exit 1
    fi
    while IFS= read -r violation; do
        [[ -z "${violation}" ]] && continue
        violations+=("${violation}")
    done <<< "${layering_output}"
fi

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
            util|utils|helper|helpers|core|common|misc|shared|base|manager|handler)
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
    # Which markdown files are prose is not decided here: the pathspecs come
    # from scripts/lib/docs-paths.sh, the one definition the CI docs-only
    # classifier reads too, so neither can widen or narrow without the other
    # seeing it. That file explains the two spellings (root-level `:(glob)*.md`
    # versus `docs/*.md`, whose default-pathspec `*` already crosses `/`) and
    # why agent-plans/** stays out. What stays local to this scan is the two
    # exemptions below, which are about this rule, not about what a doc is.
    git -C "${repo_root}" grep -n -i "${legacy_vcs_verb}" -- \
        "${giwri_docs_pathspecs[@]}" 'crates/**/*.rs' \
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

# The authored grammar has one home, `crates/giwri-grammar/src/vocabulary/`.
# A parser that spells an authored key at the read site is a second definition
# of that key, and the one nobody thinks to update when the surface moves —
# which is how the `giwri init` template came to offer a `[rituals.build]`
# table the parser reads as `[ritual.<alias>]`. `TableReader::optional` and
# `required` therefore take a named constant, never a string literal,
# everywhere outside the grammar module itself. The manifest's own file name
# is the same kind of fact with the same kind of home,
# `vocabulary::documents::PROJECT_MANIFEST`: project resolution finds a root by
# it, `init` writes it, and refusals name it.
#
# Both rules scan the same file set the same way — every tracked crate source
# outside the vocabulary module, production region only — and differ solely in
# the content filter they apply and the violation they report, so the walk
# lives here once. A filter reads `line:text` records on standard input and
# prints the records that violate its rule.
scan_production_region() {
    local path_filter="$1" content_filter="$2" message="$3"
    local path occurrence

    while IFS= read -r -d '' path; do
        case "${path}" in
            crates/giwri-grammar/src/vocabulary/*) continue ;;
        esac
        "${path_filter}" "${path}" || continue
        is_production_file "${path}" || continue
        while IFS= read -r occurrence; do
            [[ -z "${occurrence}" ]] && continue
            violations+=("${path}:${occurrence%%:*}: ${message}")
        done < <(
            production_region "${repo_root}/${path}" | "${content_filter}" || true
        )
    done < <(git -C "${repo_root}" ls-files -z -- 'crates/*/src/**')
}

# Authored keys are read through `TableReader`, which only the grammar crate
# holds, so that rule's file set is that crate's own sources.
grammar_crate_source() {
    case "$1" in
        crates/giwri-grammar/src/*.rs | crates/giwri-grammar/src/*/*.rs) return 0 ;;
    esac
    return 1
}

# The manifest name can be spelled anywhere, so that rule's file set is every
# crate source.
any_crate_source() {
    case "$1" in
        *.rs) return 0 ;;
    esac
    return 1
}

# Only the read position is scanned. A bare scan for the key *names* is not
# attempted: `name`, `path`, and `source` are ordinary words, and such a scan
# would either miss or drown.
#
# `rustfmt` breaks a call whose line would exceed the width limit, leaving
# `.required(` at end of line and the literal beneath it, so the scan carries
# an open call forward to the next non-blank line. One line of lookahead is
# enough: the wrapped shape rustfmt produces puts the first argument there,
# and a wider window would start guessing at unrelated code.
authored_key_literals() {
    awk '
        {
            separator = index($0, ":")
            text = substr($0, separator + 1)

            if (text ~ /\.(optional|required)\("/) {
                print $0
                open_call = ""
                next
            }
            if (open_call != "" && text ~ /^[[:space:]]*"/) {
                print open_call
                open_call = ""
                next
            }
            if (text ~ /^[[:space:]]*$/) {
                next
            }
            if (text ~ /\.(optional|required)\([[:space:]]*$/) {
                open_call = $0
                next
            }
            open_call = ""
        }
    '
}

# Prose may name the manifest, or discuss the attribution invariant below —
# both are described in doc comments all over the tree — so comments are
# masked and only what survives is code. The mask is lexical rather than a
# Rust tokenizer, but it is not a truncation at the first `//`: that would cut
# `"https://example.com/giwri.toml"` at the scheme and lose the re-spelling
# the rule exists to catch. A `//` opens a comment only at line start or after
# whitespace, `/* ... */` spans are stripped across lines, and neither form is
# recognized inside the other. Both content filters below that need to ignore
# comments share this one mask() definition rather than keeping their own
# copies to drift apart.
read -r -d '' mask_awk_fn <<'AWK_FN' || true
        function mask(text,   out, i, n, pair, previous) {
            out = ""
            n = length(text)
            i = 1
            while (i <= n) {
                pair = substr(text, i, 2)
                if (in_block) {
                    if (pair == "*/") { in_block = 0; i += 2 } else { i += 1 }
                    continue
                }
                if (pair == "/*") { in_block = 1; i += 2; continue }
                if (pair == "//") {
                    previous = (i == 1) ? " " : substr(text, i - 1, 1)
                    if (previous == " " || previous == "\t") { return out }
                    out = out pair
                    i += 2
                    continue
                }
                out = out substr(text, i, 1)
                i += 1
            }
            return out
        }
AWK_FN

code_outside_comments_naming() {
    awk -v name="giwri.toml" "${mask_awk_fn}"'
        {
            separator = index($0, ":")
            if (index(mask(substr($0, separator + 1)), name) > 0) { print $0 }
        }
    '
}

# **Attribution is not authorization.** `AuthorityContext::project` names the
# project an authority-bearing observation was recorded for. It is a *claim* in
# an authored file that whoever holds the project may edit, honoured because
# they are entitled to make it — which is fine for attribution and is never a
# basis for an access decision, because a decision may not rest on an assertion
# by the party the decision is about.
#
# This is a negative universal — *nothing* consults it to decide anything — and
# a unit test cannot witness one: a test sees the sites it was written about,
# where a rule sees every site there is.
#
# The forbidden shape is narrow and mechanical: the accessor appearing beside a
# comparison, a boolean connective, a branch keyword, or a membership test,
# which is what consulting a value in order to decide something looks like.
# Recording it, rendering it, and passing it along are untouched, and are all
# production does with it. The accessor spelling `.project()` is reserved for
# this one meaning; a second type growing a same-named accessor should be named
# something else rather than quietly widening what this rule reads.
attribution_consulted_as_a_decision() {
    awk "${mask_awk_fn}"'
        {
            separator = index($0, ":")
            text = mask(substr($0, separator + 1))
            if (index(text, ".project()") == 0) { next }
            if (index(text, "==") || index(text, "!=") || index(text, "&&") \
                || index(text, "||") || index(text, "if ") || index(text, "match ") \
                || index(text, "matches!") || index(text, ".contains")) {
                print $0
            }
        }
    '
}

scan_production_region any_crate_source attribution_consulted_as_a_decision \
    'the project attribution is consulted to decide something; attribution is not authorization'

scan_production_region grammar_crate_source authored_key_literals \
    'authored key spelled at the read site; import it from giwri_grammar::vocabulary'

scan_production_region any_crate_source code_outside_comments_naming \
    'the project manifest name is spelled in code; import giwri_grammar::vocabulary::documents::PROJECT_MANIFEST'

# The platform crate is declared twice in the workspace manifest on purpose:
# `giwri-engine` is the generic executor and its vocabulary rule keeps its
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

# The authored schema version is written once, as `schema_version!()`, and
# Rust fixtures spell it through that macro so a version change does not touch
# them. scripts/schema-literals.py owns the Rust lexing; like the layering
# check above, its exit status is checked explicitly so that a crash in the
# checker fails this script instead of passing with the rule unevaluated. It
# exits 0 when clean, 1 with one violation per line, and anything else is a
# crash. A root without the macro has nothing to check and passes.
set +e
schema_literals_output="$(python3 -I "${script_dir}/schema-literals.py" check \
    --root "${repo_root}")"
schema_literals_status=$?
set -e
if (( schema_literals_status > 1 )); then
    printf 'rules-check.sh: schema-literals.py exited %d unexpectedly:\n%s\n' \
        "${schema_literals_status}" "${schema_literals_output}" >&2
    exit 1
fi
if (( schema_literals_status == 1 )); then
    while IFS= read -r violation; do
        [[ -z "${violation}" ]] && continue
        violations+=("${violation}")
    done <<< "${schema_literals_output}"
fi

if (( ${#violations[@]} > 0 )); then
    printf 'GIWRI repository rules check failed:\n' >&2
    for violation in "${violations[@]}"; do
        printf '  - %s\n' "${violation}" >&2
    done
    printf '\nEvery module name must state its responsibility, GIWRI persistence terminology must distinguish Preserve from Record, the authored grammar has one home, and project attribution is never consulted to decide anything.\n' >&2
    exit 1
fi

printf 'GIWRI repository rules check passed.\n'
