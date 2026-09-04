#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
check_script="${script_dir}/architecture-check.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

repo="${tmp_dir}/repo"
mkdir -p "${repo}/crates/demo/src/formatters"
git init -q "${repo}"
git -C "${repo}" config user.email test@example.invalid
git -C "${repo}" config user.name 'GIWRI architecture test'

printf 'pub fn format_id() {}\n' > "${repo}/crates/demo/src/formatters/id.rs"
printf 'pub fn utilization() {}\n' > "${repo}/crates/demo/src/utilization.rs"
git -C "${repo}" add .

GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/utils.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: utils.rs was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/utils.rs"* ]]; then
    echo 'architecture-check test failed: utils.rs diagnostic did not name the path' >&2
    exit 1
fi

git -C "${repo}" rm -q --cached crates/demo/src/utils.rs
rm "${repo}/crates/demo/src/utils.rs"
mkdir -p "${repo}/crates/demo/src/helpers"
printf 'pub fn nope() {}\n' > "${repo}/crates/demo/src/helpers/mod.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: helpers/ was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"generic module component 'helpers' is forbidden"* ]]; then
    echo 'architecture-check test failed: helpers diagnostic was not specific' >&2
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
    echo 'architecture-check test failed: prose VCS verb was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"deprecated VCS-derived persistence terminology"* ]]; then
    echo 'architecture-check test failed: prose VCS verb diagnosis was not the expected one' >&2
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
    echo 'architecture-check test failed: a method exemption waived prose on the same line' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/mixed_method.rs"* ]]; then
    echo 'architecture-check test failed: mixed method line diagnostic did not name the path' >&2
    exit 1
fi
git -C "${repo}" rm -q --cached crates/demo/src/mixed_method.rs
rm "${repo}/crates/demo/src/mixed_method.rs"

printf 'const SQL: &str = "%s;"; // %s project state\n' "${banned_vcs_verb^^}" "${banned_vcs_verb}" \
    > "${repo}/crates/demo/src/mixed_sql.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: an SQL exemption waived prose on the same line' >&2
    exit 1
fi
if [[ "${output}" != *"crates/demo/src/mixed_sql.rs"* ]]; then
    echo 'architecture-check test failed: mixed SQL line diagnostic did not name the path' >&2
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
# is a second declaration nothing but this check holds together.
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
    echo 'architecture-check test failed: a drifted platform alias version was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"must name one version"* ]]; then
    echo 'architecture-check test failed: the alias drift diagnostic was not the expected one' >&2
    exit 1
fi

sed -i 's/posix = { package = "nix", version = "0.32" }/posix = { package = "rustix", version = "0.31" }/' "${repo}/Cargo.toml"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: a platform alias of another package was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"must stay an alias of the 'nix' package"* ]]; then
    echo 'architecture-check test failed: the alias package diagnostic was not the expected one' >&2
    exit 1
fi

# A missing alias declaration must fail loudly rather than skip validation:
# the prior check only validated when both anchored greps matched, so a
# manifest missing one side of the pair passed with no violation at all.
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", features = ["sched"] }
MANIFEST
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: a missing posix alias declaration was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"'posix'"*"missing"* ]]; then
    echo 'architecture-check test failed: the missing-alias diagnostic was not the expected one' >&2
    exit 1
fi

# A missing canonical declaration must equally fail loudly, naming that side.
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace.dependencies]
posix = { package = "nix", version = "0.31" }
MANIFEST
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: a missing canonical nix declaration was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"'nix'"*"missing"* ]]; then
    echo 'architecture-check test failed: the missing-canonical diagnostic was not the expected one' >&2
    exit 1
fi

# The canonical `nix` key must itself resolve to package `nix`. Redirecting
# it (e.g. to `rustix`) while the alias still faithfully names `nix` at a
# matching version must still fail: the alias would then be tracking the
# wrong package, and the version-equality check alone cannot see that.
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace.dependencies]
nix = { package = "rustix", version = "0.31" }
posix = { package = "nix", version = "0.31" }
MANIFEST
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'architecture-check test failed: a redirected canonical nix package was accepted' >&2
    exit 1
fi
if [[ "${output}" != *"canonical"*"'nix'"* ]]; then
    echo 'architecture-check test failed: the canonical-redirect diagnostic was not the expected one' >&2
    exit 1
fi

# Both declarations may be validly split across multiple lines at once; the
# parser must read each one through to its own closing brace independently
# rather than only tolerating a multiline canonical beside a single-line
# alias.
cat > "${repo}/Cargo.toml" <<'MANIFEST'
[workspace.dependencies]
nix = { version = "0.31", features = [
    "sched",
] }
posix = {
    package = "nix",
    version = "0.31",
}
MANIFEST
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

rm "${repo}/Cargo.toml"
git -C "${repo}" add .
GIWRI_REPO_ROOT="${repo}" bash "${check_script}" >/dev/null

printf 'GIWRI architecture-check tests passed.\n'
