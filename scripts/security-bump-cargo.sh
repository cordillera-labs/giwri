#!/usr/bin/env bash
set -euo pipefail

# Advisory-driven, conservative Cargo.lock repair across every independently
# gated GIWRI Rust workspace. Never broaden Cargo.toml constraints, insert
# [patch] replacements, change deny.toml ignores or bump the entire graph.
# Non-repairable advisories remain visible and block the scheduled run; the
# repaired lockfiles are still proposed for human review and ordinary CI.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="${GIWRI_CARGO_SECURITY_ROOT:-$(cd "${script_dir}/.." && pwd)}"
cd "$root"

dirs=(. apps/giwri-desktop/src-tauri lints/giwri_lints tools/complexity)
unresolved=false
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

for index in "${!dirs[@]}"; do
    dir="${dirs[$index]}"
    manifest="${dir}/Cargo.toml"
    lock="${dir}/Cargo.lock"
    # The workspace's cargo-deny policy is its one record of accepted
    # advisories; audit findings it ignores are not remediation work.
    policy="${dir}/deny.toml"
    if [ ! -f "$manifest" ] || [ ! -f "$lock" ] || [ ! -f "$policy" ]; then
        echo "security bump: missing manifest, lockfile or deny.toml in ${dir}" >&2
        exit 1
    fi

    echo "security bump: examining Cargo workspace ${dir}"
    before="${scratch}/${index}.before.json"
    before_log="${scratch}/${index}.before.err"
    status=0
    cargo audit --json --file "$lock" > "$before" 2> "$before_log" || status=$?
    if [ "$status" -ne 0 ] && [ "$status" -ne 1 ]; then
        cat "$before_log" >&2
        echo "security bump: cargo audit failed to query ${dir} (exit ${status})" >&2
        exit 1
    fi
    # Read a structured advisory inventory, never parse the human diagnostic.
    # A malformed/truncated report fails closed rather than appearing clean.
    python3 "${script_dir}/security-bump-cargo-report.py" "$before" "$policy" > "${scratch}/${index}.packages"

    while IFS= read -r package; do
        [ -n "$package" ] || continue
        echo "security bump: attempting conservative lockfile update for ${package} in ${dir}"
        # Cargo -p is conservative: only this exact vulnerable version and
        # transitives needed for its resolution may change. Exact manifest
        # pins or incompatible upgrade requirements remain review tasks.
        if ! cargo update --manifest-path "$manifest" --package "$package"; then
            echo "security bump: ${package} could not update within existing constraints" >&2
            # The final audit decides whether a later update resolved this.
        fi
    done < "${scratch}/${index}.packages"

    # Re-audit the *resulting* locked graph, not only the attempted packages.
    after="${scratch}/${index}.after.json"
    after_log="${scratch}/${index}.after.err"
    status=0
    cargo audit --json --file "$lock" > "$after" 2> "$after_log" || status=$?
    if [ "$status" -ne 0 ] && [ "$status" -ne 1 ]; then
        cat "$after_log" >&2
        echo "security bump: post-update cargo audit failed to query ${dir}" >&2
        exit 1
    fi
    python3 "${script_dir}/security-bump-cargo-report.py" "$after" "$policy" > "${scratch}/${index}.remaining"
    if [ -s "${scratch}/${index}.remaining" ]; then
        unresolved=true
        echo "security bump: unresolved RustSec findings in ${dir}:" >&2
        cat "${scratch}/${index}.remaining" >&2
    fi

    # The definitive gate is GIWRI's own cargo-deny configuration, including
    # its explicit advisory ignores, bans, licenses and sources. An audit-only
    # success is never a substitute for satisfying this policy.
    if ! cargo deny --manifest-path "$manifest" check; then
        unresolved=true
        echo "security bump: cargo-deny did not pass for ${dir}" >&2
    fi

    # Ensure the updated lockfile is sufficient for reproducible builds.
    cargo metadata --manifest-path "$manifest" --locked --format-version 1 --no-deps > /dev/null
done

if [ -n "${GITHUB_OUTPUT:-}" ]; then
    printf 'unresolved=%s\n' "$unresolved" >> "$GITHUB_OUTPUT"
fi
if [ "$unresolved" = true ]; then
    echo 'security bump: review the proposed lockfiles and unresolved advisory failures' >&2
else
    echo 'security bump: all four Cargo workspaces pass their advisory/policy checks'
fi
