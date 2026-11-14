#!/usr/bin/env bash
set -euo pipefail

# Mock the tool boundary: never contact the advisory DB or cargo registry.
# The fixture covers all four independent Rust workspaces (not just the root).
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/project"
for dir in . apps/giwri-desktop/src-tauri lints/giwri_lints tools/complexity; do
    mkdir -p "$tmp/project/$dir"
    printf '[package]\nname = "fixture"\nversion = "0.1.0"\n' > "$tmp/project/$dir/Cargo.toml"
    : > "$tmp/project/$dir/Cargo.lock"
done

cat > "$tmp/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "$MOCK_CALLS"
case "$1" in
    audit)
        [ "$2" = --json ] && [ "$3" = --file ] || exit 8
        mode="$(cat "$MOCK_MODE")"
        if [ "$mode" = outage ]; then echo 'advisory DB unavailable' >&2; exit 9; fi
        if [ "$mode" = malformed ]; then echo '{"missing": "inventory"}'; exit 0; fi
        if [ "$mode" = clean ] || [ -f "${MOCK_FIXED}" ]; then
            echo '{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{}}'
            exit 0
        fi
        echo '{"vulnerabilities":{"found":true,"count":1,"list":[{"package":{"name":"rustls","version":"0.23.21"},"advisory":{"id":"RUSTSEC-2099-0001"}}]},"warnings":{}}'
        exit 1
        ;;
    update)
        [ "$2" = --manifest-path ] && [ "$4" = --package ] || exit 8
        [ "$5" = 'rustls@0.23.21' ] || exit 8
        mode="$(cat "$MOCK_MODE")"
        if [ "$mode" = fix ]; then touch "$MOCK_FIXED"; fi
        if [ "$mode" = pinned ]; then exit 101; fi
        exit 0
        ;;
    deny)
        [ "$2" = --manifest-path ] && [ "$4" = check ] || exit 8
        [ "$(cat "$MOCK_MODE")" != denyfail ] || exit 1
        exit 0
        ;;
    metadata)
        [ "$2" = --manifest-path ] && [ "$4" = --locked ] || exit 8
        exit 0
        ;;
esac
exit 8
CARGO
chmod +x "$tmp/bin/cargo"

export PATH="$tmp/bin:$PATH"
export GIWRI_CARGO_SECURITY_ROOT="$tmp/project"
export MOCK_MODE="$tmp/mode" MOCK_CALLS="$tmp/calls" MOCK_FIXED="$tmp/fixed"
export GITHUB_OUTPUT="$tmp/output"

for mode in clean fix pinned unfixable outage malformed denyfail; do
    printf '%s\n' "$mode" > "$MOCK_MODE"
    : > "$MOCK_CALLS"
    : > "$GITHUB_OUTPUT"
    rm -f "$MOCK_FIXED"
    status=0
    bash "$repo_root/scripts/security-bump-cargo.sh" > "$tmp/log" 2>&1 || status=$?
    case "$mode" in
        clean)
            [ "$status" -eq 0 ]
            grep -qx 'unresolved=false' "$GITHUB_OUTPUT"
            [ "$(grep -c '^audit ' "$MOCK_CALLS")" -eq 8 ]
            ! grep -q '^update ' "$MOCK_CALLS"
            ;;
        fix)
            [ "$status" -eq 0 ]
            grep -qx 'unresolved=false' "$GITHUB_OUTPUT"
            [ "$(grep -c '^update ' "$MOCK_CALLS")" -eq 1 ]
            ;;
        pinned|unfixable)
            [ "$status" -eq 0 ]
            grep -qx 'unresolved=true' "$GITHUB_OUTPUT"
            grep -q 'unresolved RustSec' "$tmp/log"
            ;;
        denyfail)
            [ "$status" -eq 0 ]
            grep -qx 'unresolved=true' "$GITHUB_OUTPUT"
            grep -q 'cargo-deny did not pass' "$tmp/log"
            ;;
        outage|malformed)
            [ "$status" -ne 0 ]
            [ ! -s "$GITHUB_OUTPUT" ]
            ! grep -q '^update ' "$MOCK_CALLS"
            ;;
    esac
done

# Structured report edges: an unsound warning is actionable; notice and
# unmaintained are not rewritten. A mismatched count is not a clean report.
cat > "$tmp/audit.json" <<'JSON'
{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{"unsound":[{"package":{"name":"tokio","version":"1.0.0"}}],"unmaintained":[{"package":{"name":"old","version":"0.1.0"}}],"notice":[]}}
JSON
[ "$(python3 "$repo_root/scripts/security-bump-cargo-report.py" "$tmp/audit.json")" = 'tokio@1.0.0' ]
cat > "$tmp/audit.json" <<'JSON'
{"vulnerabilities":{"found":false,"count":1,"list":[]},"warnings":{}}
JSON
if python3 "$repo_root/scripts/security-bump-cargo-report.py" "$tmp/audit.json" > /dev/null 2>&1; then
    echo 'security bump test: inconsistent advisory count was accepted' >&2
    exit 1
fi

echo 'GIWRI Cargo security remediation mock tests passed.'
