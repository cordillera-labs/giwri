#!/usr/bin/env bash
set -euo pipefail

# The node graph's analogue of `cargo deny check`, for the same reason the root
# workspace has one: a dependency graph the repository builds is a dependency
# graph it answers for (docs/engineering-rules.md, "Supply-chain gate"). Until
# the desktop application arrived this repository's node graph was one pinned
# scanner behind a lockfile, and that narrowness was written down as an explicit
# exemption. The graph is now a pnpm workspace with a real dependency tree, so
# the exemption is closed and this is what replaced it.
#
# Three questions, cheapest and most local first, network last:
#
#   1. integrity — package.json pins an exact packageManager and pnpm-lock.yaml
#      exists. The installs every gate performs are
#      `pnpm install --frozen-lockfile --ignore-scripts`, which is the actual
#      lock-consistency check; this asserts the boundary those installs rely on
#      is still in place.
#   2. licenses — every license in the installed graph is on the allow-list
#      below, which holds exactly what the graph carries and nothing wider (the
#      way tools/complexity/deny.toml does for its Cargo graph).
#   3. advisories — `pnpm audit --audit-level=high` fails on a high or critical
#      advisory.
#
# `pnpm install --offline` is deliberately NOT used as an integrity criterion:
# offline success also depends on the state of the local pnpm store, so a cold
# store would read as a supply-chain failure.
#
# Usage: scripts/node-supply-chain.sh
#
# GIWRI_NODE_ROOT names another directory to gate instead of this checkout,
# GIWRI_NODE_LICENSES_JSON names a `pnpm licenses list --json` report to judge
# instead of asking pnpm for this checkout's, and GIWRI_NODE_SKIP_AUDIT=1 ends
# the run after the license stage. All three exist for
# scripts/node-supply-chain.test.sh: the first two so it can present a graph
# carrying a disallowed license, or a manifest with no pin, without installing
# either; the third so its positive fixture judges this workspace's real
# licenses without a second registry round trip -- the advisory audit runs
# once per gate, by the gate itself, which follows the witness in both CI and
# scripts/desktop-check.sh. The gate never sets any of them.

cd "$(dirname "${BASH_SOURCE[0]}")/.."
repo_root="$(pwd)"
root="${GIWRI_NODE_ROOT:-${repo_root}}"

# Host requirements, named before they are needed rather than discovered
# through the failures they cause (docs/engineering-rules.md, "Silence is not
# success").
if ! command -v node >/dev/null 2>&1 || ! command -v pnpm >/dev/null 2>&1; then
    echo "the node supply-chain gate cannot run on this host. Missing: node and pnpm (node >= 22)" >&2
    echo "On Ubuntu: sudo apt install nodejs, then 'corepack enable' or 'npm install -g pnpm@12.3.4'" >&2
    echo "The Cordillera Labs dev bootstrap (scripts/bootstrap-dev.sh) names them too." >&2
    exit 1
fi

# --- 1. integrity ----------------------------------------------------------

if [ ! -r "${root}/pnpm-lock.yaml" ]; then
    echo "node supply-chain gate: ${root}/pnpm-lock.yaml is missing." >&2
    echo "The lockfile is this graph's integrity boundary; every gate installs with --frozen-lockfile." >&2
    exit 1
fi

package_manager="$(python3 -c \
    'import json,sys; print(json.load(open(sys.argv[1])).get("packageManager",""))' \
    "${root}/package.json" 2>/dev/null || true)"
if [[ ! "${package_manager}" =~ ^pnpm@[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "node supply-chain gate: ${root}/package.json must pin an exact packageManager." >&2
    echo "packageManager is '${package_manager}', expected pnpm@<major>.<minor>.<patch>." >&2
    exit 1
fi

# --- 2. licenses -----------------------------------------------------------

licenses_json="$(mktemp)"
trap 'rm -f "${licenses_json}"' EXIT
if [ -n "${GIWRI_NODE_LICENSES_JSON:-}" ]; then
    cat "${GIWRI_NODE_LICENSES_JSON}" > "${licenses_json}"
elif ! (cd "${root}" && pnpm licenses list --json) > "${licenses_json}" 2>"${licenses_json}.err"; then
    echo "node supply-chain gate: 'pnpm licenses list --json' failed, so no license was judged." >&2
    cat "${licenses_json}.err" >&2 || true
    rm -f "${licenses_json}.err"
    exit 1
fi
rm -f "${licenses_json}.err"

# The allow-list is exactly what the installed graph carries on 2026-09-10,
# recorded from `pnpm licenses list --json` rather than copied from a wider
# policy. Adding an identifier is a deliberate, greppable decision.
#
#   MIT, Apache-2.0, ISC, BSD-2-Clause, BSD-3-Clause — the ordinary permissive
#     set, the same shape the root deny.toml allows.
#   Apache-2.0 OR MIT — the Tauri packages (@tauri-apps/api, @tauri-apps/cli
#     and its platform binary) offer a choice of two licenses already allowed
#     above; pnpm reports the expression, not a resolution of it.
#   BlueOak-1.0.0 — minimatch. A modern permissive license (OSI-approved,
#     no copyleft, patent grant); not on the Cargo side's list because no Rust
#     dependency uses it.
#   MPL-2.0 — lightningcss and its platform binary, the CSS transformer Vite
#     uses. Weak, file-level copyleft: it obliges publishing modifications to
#     those files, which the repository does not make, and it does not reach
#     the code that merely uses the tool.
#
# Nothing here is a copyleft license that reaches this repository's own
# sources; a GPL or AGPL identifier arriving in this graph is a decision for a
# person, which is what failing here asks for.
python3 - "${licenses_json}" <<'PYTHON'
import json
import sys

ALLOWED = {
    "MIT",
    "Apache-2.0",
    "Apache-2.0 OR MIT",
    "ISC",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BlueOak-1.0.0",
    "MPL-2.0",
}

try:
    report = json.load(open(sys.argv[1]))
except (OSError, ValueError) as error:
    print(f"node supply-chain gate: the licenses report could not be read: {error}", file=sys.stderr)
    raise SystemExit(1)

if not isinstance(report, dict) or not report:
    print(
        "node supply-chain gate: the licenses report named no package at all, "
        "so nothing was judged. Install the workspace first: "
        "pnpm install --frozen-lockfile --ignore-scripts",
        file=sys.stderr,
    )
    raise SystemExit(1)

refused = []
judged = 0
for license_id, packages in sorted(report.items()):
    for package in packages:
        judged += 1
        if license_id not in ALLOWED:
            refused.append(f"  {package.get('name', '<unnamed>')}: {license_id}")

if refused:
    print(
        "node supply-chain gate: the installed node graph carries licenses that "
        "are not on the allow-list in scripts/node-supply-chain.sh:",
        file=sys.stderr,
    )
    print("\n".join(refused), file=sys.stderr)
    print(
        "Widen the allow-list with the reason beside it, or remove the dependency.",
        file=sys.stderr,
    )
    raise SystemExit(1)

print(f"node supply-chain gate: {judged} packages, every license on the allow-list.")
PYTHON

# --- 3. advisories ---------------------------------------------------------

if [ "${GIWRI_NODE_SKIP_AUDIT:-}" = "1" ]; then
    echo "GIWRI node supply-chain gate: licenses judged; advisory audit skipped by request (witness mode)."
    exit 0
fi

# Last, because it is the one question that needs the registry. A non-zero exit
# means either a high/critical advisory or a registry that could not be
# reached, and neither is a pass: an unreachable registry must fail legibly
# rather than be read as "no advisories".
audit_output=""
audit_status=0
audit_output="$( (cd "${root}" && pnpm audit --audit-level=high) 2>&1 )" || audit_status=$?
printf '%s\n' "${audit_output}"
if [ "${audit_status}" -ne 0 ]; then
    echo "node supply-chain gate: 'pnpm audit --audit-level=high' did not pass." >&2
    echo "Either a high or critical advisory is reported above, or the registry could not be reached." >&2
    echo "Both are refusals: an advisory gate that could not ask is not an advisory gate that passed." >&2
    exit 1
fi

echo "GIWRI node supply-chain gate passed."
