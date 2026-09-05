#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/alias-check.py — the canonical/alias platform-crate
# dependency check. A prior bash/awk line scanner over this same invariant had
# several unfixable classes (no table scoping, column-0 anchoring, braces in
# strings/comments, and no source-selector awareness), so this drives the real
# TOML-parsing replacement directly against many shapes of Cargo.toml.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
checker="${script_dir}/alias-check.py"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

failures=0

fail() {
    printf 'alias-check test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

# Runs the checker against a manifest given on stdin, capturing merged output
# and exit code into `out` and `status`.
run_checker() {
    local manifest="${tmp_dir}/Cargo.toml"
    cat > "${manifest}"
    set +e
    out="$(python3 "${checker}" "${manifest}" 2>&1)"
    status=$?
    set -e
}

expect_status() {
    local want="$1" what="$2"
    if [[ "${status}" != "${want}" ]]; then
        fail "${what}: expected exit ${want}, got ${status}. Output:
${out}"
    fi
}

expect_output() {
    local needle="$1" what="$2"
    if [[ "${out}" != *"${needle}"* ]]; then
        fail "${what}: output did not carry '${needle}'. Output:
${out}"
    fi
}

expect_no_output() {
    local what="$1"
    if [[ -n "${out}" ]]; then
        fail "${what}: expected no output, got:
${out}"
    fi
}

# -----------------------------------------------------------------------
# The sound shape: single-line, multi-line, and mixed declarations all pass.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", features = ["sched"] }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 0 'sound single-line pair'
expect_no_output 'sound single-line pair prints nothing'

run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", features = [
    "sched",
    "mount",
] }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 0 'sound multiline pair'
expect_no_output 'sound multiline pair prints nothing'

# A bare version string (no table) is a valid Cargo dependency shape too.
run_checker <<'MANIFEST'
[workspace.dependencies]
nix = "0.31"
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 0 'canonical as a bare version string'

# -----------------------------------------------------------------------
# Drift and misdirection.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31" }
posix = { package = "nix", version = "0.32" }
MANIFEST
expect_status 1 'version drift'
expect_output 'must name one version' 'version drift names the invariant'

run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31" }
posix = { package = "rustix", version = "0.31" }
MANIFEST
expect_status 1 'alias of the wrong package'
expect_output "must stay an alias of the 'nix' package" 'wrong-package alias names the invariant'

run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { package = "rustix", version = "0.31" }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 1 'canonical redirected'
expect_output "canonical 'nix'" 'canonical redirect names the invariant'

# -----------------------------------------------------------------------
# Missing declarations, including the whole table.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31" }
MANIFEST
expect_status 1 'missing posix'
expect_output "'posix'" 'missing posix names the key'
expect_output 'missing' 'missing posix says missing'

run_checker <<'MANIFEST'
[workspace.dependencies]
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 1 'missing canonical nix'
expect_output "'nix'" 'missing canonical names the key'
expect_output 'missing' 'missing canonical says missing'

# No [workspace.dependencies] table at all — not merely an empty one.
run_checker <<'MANIFEST'
[workspace]
members = ["crates/*"]
MANIFEST
expect_status 1 'missing table'
expect_output '[workspace.dependencies]' 'missing table names the table'
expect_output 'missing' 'missing table says missing'

# -----------------------------------------------------------------------
# Formatting a real TOML parser must not care about: indentation, and braces
# or `nix`/`posix`-shaped text sitting inside a comment.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
[workspace.dependencies]
    nix = { version = "0.31", features = ["sched"] }
    posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 0 'indented declarations'
expect_no_output 'indented declarations print nothing'

run_checker <<'MANIFEST'
[workspace.dependencies]
# posix = { package = "wrong", version = "9.9" } -- a decoy in a comment
# a brace in a comment: } { should not end or extend anything
nix = { version = "0.31", features = ["sched"] }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 0 'braces and decoys inside a comment'
expect_no_output 'braces and decoys inside a comment print nothing'

# -----------------------------------------------------------------------
# A same-named key in an unrelated table must never be read as the workspace
# declaration — the original bash/awk scanner searched the whole file for the
# first anchored match, so an unrelated `nix`/`posix` table earlier in the
# file (with matching, or even mismatching, fields) could shadow or spoof the
# real declarations either way.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
[some.unrelated.table]
nix = { package = "totally-different", version = "1.0" }
posix = { package = "also-different", version = "2.0" }

[workspace.dependencies]
nix = { version = "0.31" }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 0 'unrelated table with matching keys does not shadow the real pair'
expect_no_output 'unrelated table with matching keys prints nothing'

run_checker <<'MANIFEST'
[some.unrelated.table]
nix = { version = "0.31" }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 1 'unrelated table cannot stand in for a missing workspace table'
expect_output '[workspace.dependencies]' 'unrelated table cannot stand in for a missing workspace table'

# -----------------------------------------------------------------------
# A source selector on either declaration defeats the package/version
# comparison: a same-version, same-package-name entry can still resolve from
# a different place. Neither declaration may pin one.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", git = "https://example.invalid/nix.git" }
posix = { package = "nix", version = "0.31" }
MANIFEST
expect_status 1 'canonical pins a git source'
expect_output "'nix'" 'git source names the canonical key'
expect_output "'git'" 'git source names the field'

run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31" }
posix = { package = "nix", version = "0.31", path = "../vendor/nix" }
MANIFEST
expect_status 1 'alias pins a path source'
expect_output "'posix'" 'path source names the alias key'
expect_output "'path'" 'path source names the field'

run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", registry = "my-registry" }
posix = { package = "nix", version = "0.31", branch = "main" }
MANIFEST
expect_status 1 'both declarations pin a source'
expect_output "'registry'" 'both-pinned names the registry field'
expect_output "'branch'" 'both-pinned names the branch field'

run_checker <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", tag = "v0.31.0" }
posix = { package = "nix", version = "0.31", rev = "deadbeef" }
MANIFEST
expect_status 1 'tag and rev selectors are both rejected'
expect_output "'tag'" 'tag selector is named'
expect_output "'rev'" 'rev selector is named'

# -----------------------------------------------------------------------
# A manifest that is not valid TOML at all must fail loudly rather than crash
# or be silently accepted.
# -----------------------------------------------------------------------
run_checker <<'MANIFEST'
this is not valid TOML at all { [
MANIFEST
expect_status 1 'invalid TOML'
expect_output 'could not be parsed as TOML' 'invalid TOML says so'

# -----------------------------------------------------------------------
# An absent manifest is not this script's finding to raise.
# -----------------------------------------------------------------------
set +e
out="$(python3 "${checker}" "${tmp_dir}/does-not-exist/Cargo.toml" 2>&1)"
status=$?
set -e
expect_status 0 'absent manifest'
expect_no_output 'absent manifest prints nothing'

if (( failures > 0 )); then
    printf '\n%d alias-check test(s) failed.\n' "${failures}" >&2
    exit 1
fi

printf 'GIWRI alias-check tests passed.\n'
