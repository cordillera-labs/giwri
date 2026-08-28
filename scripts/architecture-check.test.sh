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
git -C "${repo}" add .

printf 'GIWRI architecture-check tests passed.\n'
