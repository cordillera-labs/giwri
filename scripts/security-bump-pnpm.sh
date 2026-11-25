#!/usr/bin/env bash
set -euo pipefail

# pnpm 12 advisory-only patch proposal. Keep network uncertainty separate from
# an actual security finding; an unavailable registry is never "clean".
# The alternate root is used only by the mocked regression test.
root="$(cd "$(dirname "$0")/.." && pwd)"
fixture_root="$(printenv GIWRI_SECURITY_BUMP_ROOT || true)"
if [ -n "$fixture_root" ]; then root="$fixture_root"; fi
cd "$root"

audit_json="$(mktemp)"
audit_error="$(mktemp)"
trap 'rm -f "$audit_json" "$audit_error"' EXIT

audit_verdict() {
    local rc=0
    pnpm audit --json --audit-level=high > "$audit_json" 2> "$audit_error" || rc=$?
    # The audit result must be a parseable report showing real advisory counts.
    # If the registry failed or pnpm changed its output shape, refuse rather
    # than silently promoting an outage to "no known vulnerability".
    node - "$audit_json" "$rc" <<'NODE'
const fs = require('node:fs');
const [path, rawCode] = process.argv.slice(2);
const code = Number(rawCode);
let report;
try {
  report = JSON.parse(fs.readFileSync(path, 'utf8'));
} catch {
  console.error('security bump: audit did not return a JSON advisory report');
  process.exit(2);
}
const counts = report?.metadata?.vulnerabilities;
let affected;
if (counts && typeof counts === 'object' &&
    (typeof counts.high === 'number' || typeof counts.critical === 'number')) {
  affected = (counts.high || 0) + (counts.critical || 0);
} else {
  const entries = report?.advisories ?? report?.vulnerabilities;
  if (!entries || typeof entries !== 'object' || Array.isArray(entries)) {
    console.error('security bump: audit report has no recognizable advisory inventory');
    process.exit(2);
  }
  affected = Object.values(entries).filter(item =>
    item && (item.severity === 'high' || item.severity === 'critical')).length;
}
if (!Number.isInteger(affected) || affected < 0 ||
    (affected > 0 && code === 0) || (affected === 0 && code !== 0)) {
  console.error('security bump: advisory count and pnpm exit status disagree');
  process.exit(2);
}
process.stdout.write(affected ? 'vulnerable' : 'clean');
NODE
}

write_result() {
    local unresolved="$1"
    local output_file
    output_file="$(printenv GITHUB_OUTPUT || true)"
    if [ -n "$output_file" ]; then
        printf 'unresolved=%s\n' "$unresolved" >> "$output_file"
    fi
}

before="$(audit_verdict)" || {
    cat "$audit_error" >&2
    echo 'security bump: audit could not be established; no patch attempted' >&2
    exit 1
}
if [ "$before" = clean ]; then
    echo 'security bump: no high or critical pnpm advisories'
    write_result false
    exit 0
fi

echo 'security bump: confirmed high/critical advisories; attempting updates'
# First prefer changing resolved versions inside existing declared ranges.
# Exact pins cannot always move this way; a targeted override is the fallback.
if ! pnpm audit --fix=update --audit-level=high; then
    echo 'security bump: some lockfile-only updates were not possible'
fi

after_update="$(audit_verdict)" || {
    cat "$audit_error" >&2
    echo 'security bump: post-update advisory query failed; refusing uncertain patch' >&2
    exit 1
}
if [ "$after_update" = vulnerable ]; then
    if ! pnpm audit --fix --audit-level=high; then
        echo 'security bump: some vulnerabilities have no automatic override fix'
    fi
fi

# A proposed PR must contain reproducible, frozen-installable lockfile state.
pnpm install --lockfile-only --ignore-scripts
pnpm install --frozen-lockfile --ignore-scripts

final="$(audit_verdict)" || {
    cat "$audit_error" >&2
    echo 'security bump: final advisory query failed; refusing uncertain patch' >&2
    exit 1
}
if [ "$final" = vulnerable ]; then
    echo 'security bump: high/critical advisories remain; manual fix required'
    write_result true
else
    echo 'security bump: patched graph has no known high/critical advisories'
    write_result false
fi
