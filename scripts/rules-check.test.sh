#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
check_script="${script_dir}/rules-check.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

repo="${tmp_dir}/repo"
mkdir -p "${repo}/crates/demo/src/formatters"
git init -q "${repo}"
git -C "${repo}" config user.email test@example.invalid
git -C "${repo}" config user.name 'GIWRI rule challenge'

printf 'pub fn format_id() {}\n' > "${repo}/crates/demo/src/formatters/id.rs"
printf 'pub fn utilization() {}\n' > "${repo}/crates/demo/src/utilization.rs"
git -C "${repo}" add .

GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/utils.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: utils.rs was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/utils.rs"* ]]; then
    echo 'rules-check test failed: utils.rs diagnostic did not name the path' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/utils.rs
rm "${repo}/crates/demo/src/utils.rs"
mkdir -p "${repo}/crates/demo/src/helpers"
printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/helpers/mod.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: helpers/ was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"generic module component 'helpers' is forbidden"* ]]; then
    echo 'rules-check test failed: helpers diagnostic was not specific' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/helpers/mod.rs
rm -rf "${repo}/crates/demo/src/helpers"

# The banned VCS-derived persistence verb must still be rejected in ordinary
# GIWRI prose, even after the third-party API exemption exists. The verb is
# built from parts here so this fixture file does not itself trip the check.
banned_vcs_verb="com""mit"
printf '// preserve the record and %s it once finalized\n' "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/prose.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: prose VCS verb was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"deprecated VCS-derived persistence terminology"* ]]; then
    echo 'rules-check test failed: prose VCS verb diagnosis was not the expected one' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/prose.rs
rm "${repo}/crates/demo/src/prose.rs"

# A third-party API's own finalize-call method (e.g. a redb/rusqlite
# transaction) is exempt: it is mechanically recognizable as `.<verb>(`.
printf 'pub fn finalize(tx: Transaction) -> Result<()> {\n    tx.commit()\n}\n' \
    > "${repo}/crates/demo/src/store_txn.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

git -C "${repo}" rm -q --cached crates/demo/src/store_txn.rs
rm "${repo}/crates/demo/src/store_txn.rs"

# The uppercase SQL keyword form of the verb inside a string literal is also
# exempt, as long as it is not otherwise adjacent to GIWRI prose.
printf 'pub const FINALIZE_SQL: &str = "COMMIT;";\n' > "${repo}/crates/demo/src/store_sql.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

git -C "${repo}" rm -q --cached crates/demo/src/store_sql.rs
rm "${repo}/crates/demo/src/store_sql.rs"

# An allowed spelling never waives the rest of its line. A third-party method
# call beside GIWRI prose using the verb is still a violation, and so is the
# SQL keyword beside such prose: the exemption masks the permitted occurrence
# and the residue of the line is scanned exactly like any other line.
printf 'tx.%s(); // %s the authoritative record\n' "${banned_vcs_verb}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/mixed_method.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a method exemption waived prose on the same line' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/mixed_method.rs"* ]]; then
    echo 'rules-check test failed: mixed method line diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/demo/src/mixed_method.rs
rm "${repo}/crates/demo/src/mixed_method.rs"

# The widened scan (CI docs-only fast-path plan, checklist §2) must reach
# CLAUDE.md and FUTURE_SCALING_CONCERNS.md, and docs/*.md must already reach a
# subdirectory (the default git pathspec's `*` crosses `/`) so nobody widens
# it to `docs/**/*.md` later and turns the scan off. agent-plans/ stays a
# deliberately unscanned third class.
printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/CLAUDE.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in CLAUDE.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"CLAUDE.md"* ]]; then
    echo 'rules-check test failed: CLAUDE.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached CLAUDE.md
rm "${repo}/CLAUDE.md"

printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/FUTURE_SCALING_CONCERNS.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in FUTURE_SCALING_CONCERNS.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"FUTURE_SCALING_CONCERNS.md"* ]]; then
    echo 'rules-check test failed: FUTURE_SCALING_CONCERNS.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached FUTURE_SCALING_CONCERNS.md
rm "${repo}/FUTURE_SCALING_CONCERNS.md"

# The root-level scan is a glob, not a list of names: a markdown file added at
# the repository root later is in scope the day it appears, with nobody having
# to remember to name it. This fixture is the file nobody thought of.
printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/SOMETHING.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in a new root-level SOMETHING.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"SOMETHING.md"* ]]; then
    echo 'rules-check test failed: SOMETHING.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached SOMETHING.md
rm "${repo}/SOMETHING.md"

mkdir -p "${repo}/docs/sub"
printf '# notes\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/docs/sub/x.md"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: the banned verb in docs/sub/x.md was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"docs/sub/x.md"* ]]; then
    echo 'rules-check test failed: docs/sub/x.md diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached docs/sub/x.md
rm -rf "${repo}/docs/sub"

mkdir -p "${repo}/agent-plans"
printf '# plan\n\n%s the record\n' "${banned_vcs_verb}" > "${repo}/agent-plans/x.md"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached agent-plans/x.md
rm -rf "${repo}/agent-plans"
git -C "${repo}" add .

printf 'const SQL: &str = "%s;"; // %s project state\n' "${banned_vcs_verb^^}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/mixed_sql.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: an SQL exemption waived prose on the same line' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/mixed_sql.rs"* ]]; then
    echo 'rules-check test failed: mixed SQL line diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/demo/src/mixed_sql.rs
rm "${repo}/crates/demo/src/mixed_sql.rs"

# Two allowed spellings on one line stay allowed: masking is repeated until
# no permitted occurrence remains, so a line is judged by its residue alone.
printf 'const SQL: &str = "%s; %s;";\n' "${banned_vcs_verb^^}" "${banned_vcs_verb^^}" \
    > "${repo}/crates/demo/src/double_sql.rs"
printf 'pub fn finalize(a: T, b: T) { a.%s(); b.%s(); }\n' "${banned_vcs_verb}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/double_method.rs"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null
git -C "${repo}" rm -q --cached crates/demo/src/double_sql.rs crates/demo/src/double_method.rs
rm "${repo}/crates/demo/src/double_sql.rs" "${repo}/crates/demo/src/double_method.rs"
git -C "${repo}" add .

# The platform crate's two workspace declarations must stay one package at one
# version: Cargo cannot inherit a dependency under a second key, so the alias
# is a second declaration nothing but this check holds together. This is
# scripts/alias-check.py's territory; scripts/alias-check.test.sh exercises it
# directly with many more shapes. These fixtures cover the end-to-end wiring
# through rules-check.sh, including the case where Cargo.toml is
# missing entirely.
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", features = [
    "sched",
] }
posix = { package = "nix", version = "0.31" }
MANIFEST
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

sed -i 's/posix = { package = "nix", version = "0.31" }/posix = { package = "nix", version = "0.32" }/' "${repo}/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a drifted platform alias version was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"must name one version"* ]]; then
    echo 'rules-check test failed: the alias drift diagnostic was not the expected one' >&2
    exit 1
fi

rm "${repo}/Cargo.toml"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'GIWRI rules-check challenge tests passed.\n'
