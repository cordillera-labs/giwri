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

printf 'GIWRI architecture-check tests passed.\n'
