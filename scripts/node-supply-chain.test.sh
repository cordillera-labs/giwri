#!/usr/bin/env bash
set -euo pipefail

# Witness tests for scripts/node-supply-chain.sh — the node graph's analogue of
# `cargo deny check`. A repository-rule guard that silently stops recognizing
# its target is worse than no guard (docs/engineering-rules.md, "Checks need
# evidence that they bite"), and a supply-chain gate is exactly the kind of
# check that is only ever observed green.
#
# The three refusals it must still be able to make are exercised against
# fixtures: a graph carrying a license that is not on the allow-list, a
# licenses report that judged nothing at all, and a manifest or lockfile that
# no longer pins what the gate assumes. The allow-list's positive side is
# witnessed against the real installed graph, which is the only graph whose
# licenses the allow-list actually claims to describe.
#
# The license fixtures are substituted reports over the REAL root, so the
# passing and failing runs differ in exactly one input. The pin/lock fixtures
# use a scratch root, and are refused before the gate reaches pnpm at all, so
# they need neither an installed graph nor the network.

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"
gate="${script_dir}/node-supply-chain.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "${tmp_dir}"' EXIT

failures=0

fail() {
    printf 'node supply-chain test failed: %s\n' "$1" >&2
    failures=$((failures + 1))
}

out=''
status=0

# run <description> [env assignments...] — runs the gate, capturing output.
run_gate() {
    set +e
    out="$(env "$@" bash "${gate}" 2>&1)"
    status=$?
    set -e
}

expect_refusal() {
    local what="$1" needle="$2"
    if (( status == 0 )); then
        fail "${what}: the gate passed; output:
${out}"
        return
    fi
    if [[ "${out}" != *"${needle}"* ]]; then
        fail "${what}: the refusal did not say '${needle}'; output:
${out}"
    fi
}

# ---------------------------------------------------------------------------
# The real installed graph passes. This is the allow-list's positive fixture:
# it is a claim about this workspace's licenses, so it is asserted against this
# workspace, and it needs that workspace installed (an uninstalled tree reports
# every license as "Unknown"). The advisory stage is skipped here on purpose:
# it is the one stage that asks the registry, and the gate itself runs it
# immediately after this harness in CI and in scripts/desktop-check.sh, so a
# second round trip would prove nothing and would let a registry hiccup fail
# the witness before the gate ran.
# ---------------------------------------------------------------------------
run_gate GIWRI_NODE_SKIP_AUDIT=1
if (( status != 0 )); then
    fail "the real installed graph did not pass the gate; output:
${out}"
fi
if [[ "${out}" != *"every license on the allow-list"* ]]; then
    fail "the passing run did not report that it judged the licenses; output:
${out}"
fi
if [[ "${out}" != *"advisory audit skipped by request"* ]]; then
    fail "the witness-mode run did not say it skipped the audit; output:
${out}"
fi

# ---------------------------------------------------------------------------
# A graph carrying a disallowed license is refused, and the refusal names the
# package and the license rather than only exiting non-zero.
# ---------------------------------------------------------------------------
cat > "${tmp_dir}/gpl-licenses.json" <<'JSON'
{
  "MIT": [{"name": "ordinary-package", "versions": ["1.0.0"], "license": "MIT"}],
  "GPL-3.0-only": [{"name": "copyleft-package", "versions": ["2.0.0"], "license": "GPL-3.0-only"}]
}
JSON
run_gate "GIWRI_NODE_LICENSES_JSON=${tmp_dir}/gpl-licenses.json"
expect_refusal 'a disallowed license is refused' 'copyleft-package: GPL-3.0-only'
if [[ "${out}" == *"every license on the allow-list"* ]]; then
    fail 'the disallowed-license run also claimed every license was allowed'
fi

# ---------------------------------------------------------------------------
# A licenses report that names no package at all is refused rather than read as
# "nothing disallowed" (docs/engineering-rules.md, "Silence is not success"):
# an uninstalled workspace reports an empty object, and a gate that passed on
# it would be judging nothing.
# ---------------------------------------------------------------------------
printf '{}\n' > "${tmp_dir}/empty-licenses.json"
run_gate "GIWRI_NODE_LICENSES_JSON=${tmp_dir}/empty-licenses.json"
expect_refusal 'an empty licenses report is refused' 'named no package at all'

# ---------------------------------------------------------------------------
# The integrity stage: a scratch root whose manifest or lockfile no longer
# carries what every gate's `--frozen-lockfile` install relies on.
# ---------------------------------------------------------------------------
fixture="${tmp_dir}/fixture"
mkdir -p "${fixture}"

write_manifest() {
    printf '{\n  "name": "fixture",\n  "private": true,\n  "packageManager": %s\n}\n' "$1" \
        > "${fixture}/package.json"
}

write_manifest '"pnpm@12.3.4"'
run_gate "GIWRI_NODE_ROOT=${fixture}"
expect_refusal 'a missing lockfile is refused' 'pnpm-lock.yaml is missing'

printf 'lockfileVersion: "9.0"\n' > "${fixture}/pnpm-lock.yaml"

write_manifest '"pnpm@^12.3.4"'
run_gate "GIWRI_NODE_ROOT=${fixture}"
expect_refusal 'a range packageManager pin is refused' "packageManager is 'pnpm@^12.3.4'"

write_manifest '"pnpm"'
run_gate "GIWRI_NODE_ROOT=${fixture}"
expect_refusal 'an unversioned packageManager pin is refused' 'must pin an exact packageManager'

printf '{\n  "name": "fixture",\n  "private": true\n}\n' > "${fixture}/package.json"
run_gate "GIWRI_NODE_ROOT=${fixture}"
expect_refusal 'an absent packageManager pin is refused' 'must pin an exact packageManager'

# The same scratch root with an exact pin and a lockfile gets past the
# integrity stage — the negative fixtures above fail for the reason claimed,
# not because a scratch root can never pass this stage.
write_manifest '"pnpm@12.3.4"'
run_gate "GIWRI_NODE_ROOT=${fixture}" "GIWRI_NODE_LICENSES_JSON=${tmp_dir}/empty-licenses.json"
if [[ "${out}" == *"packageManager"* || "${out}" == *"pnpm-lock.yaml is missing"* ]]; then
    fail "an exact pin beside a lockfile was still refused by the integrity stage; output:
${out}"
fi

if (( failures > 0 )); then
    printf '\n%d node supply-chain test(s) failed.\n' "${failures}" >&2
    exit 1
fi

printf 'GIWRI node supply-chain gate tests passed.\n'
