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
    # Each workspace's deny.toml is where its accepted advisories live.
    printf '[advisories]\nversion = 2\nignore = []\n' > "$tmp/project/$dir/deny.toml"
done

cat > "$tmp/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "$MOCK_CALLS"
case "$1" in
    audit)
        [ "$2" = --json ] && [ "$3" = --file ] || exit 8
        mode="$(cat "$MOCK_MODE")"
        if [ "$mode" = accepted ]; then
            # Reported only in the Tauri workspace, as glib 0.18 is in reality.
            case "$4" in
                *src-tauri/Cargo.lock) ;;
                *) echo '{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{}}'; exit 0 ;;
            esac
            echo '{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{"unsound":[{"package":{"name":"glib","version":"0.18.5"},"advisory":{"id":"RUSTSEC-2024-0429"}}]}}'
            exit 0
        fi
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

accepting="$tmp/project/apps/giwri-desktop/src-tauri/deny.toml"
for mode in clean fix pinned unfixable outage malformed denyfail accepted unaccepted nodeny; do
    printf '%s\n' "$mode" > "$MOCK_MODE"
    : > "$MOCK_CALLS"
    : > "$GITHUB_OUTPUT"
    rm -f "$MOCK_FIXED"
    printf '[advisories]\nversion = 2\nignore = []\n' > "$accepting"
    [ -f "$tmp/project/tools/complexity/deny.toml.away" ] && \
        mv "$tmp/project/tools/complexity/deny.toml.away" "$tmp/project/tools/complexity/deny.toml"
    case "$mode" in
        accepted)
            printf '[advisories]\nversion = 2\nignore = [\n  { id = "RUSTSEC-2024-0429", reason = "fixture" },\n]\n' > "$accepting"
            ;;
        unaccepted)
            # The same finding, in a workspace whose deny.toml does not accept it.
            ;;
        nodeny)
            mv "$tmp/project/tools/complexity/deny.toml" "$tmp/project/tools/complexity/deny.toml.away"
            ;;
    esac
    [ "$mode" = unaccepted ] && echo accepted > "$MOCK_MODE"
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
        accepted)
            # An advisory the workspace's cargo-deny policy accepts is neither
            # repaired nor reported as unresolved: one list of exceptions.
            [ "$status" -eq 0 ]
            grep -qx 'unresolved=false' "$GITHUB_OUTPUT"
            ! grep -q '^update ' "$MOCK_CALLS"
            ;;
        unaccepted)
            [ "$status" -eq 0 ]
            grep -qx 'unresolved=true' "$GITHUB_OUTPUT"
            grep -q 'glib@0.18.5' "$tmp/log"
            ;;
        nodeny)
            # No policy file is not an empty exception list: refuse.
            [ "$status" -ne 0 ]
            [ ! -s "$GITHUB_OUTPUT" ]
            grep -q 'deny.toml' "$tmp/log"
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

# Accepted exceptions come from deny.toml's [advisories] ignore list, in
# either of cargo-deny's spellings; an unlisted id stays actionable, and so
# does a finding with no advisory id (a yanked release) whatever is listed.
cat > "$tmp/deny.toml" <<'TOML'
[advisories]
version = 2
ignore = [
    "RUSTSEC-2000-0001",
    { id = "RUSTSEC-2000-0002", reason = "fixture" },
]
TOML
cat > "$tmp/audit.json" <<'JSON'
{"vulnerabilities":{"found":true,"count":2,"list":[{"package":{"name":"a","version":"1.0.0"},"advisory":{"id":"RUSTSEC-2000-0001"}},{"package":{"name":"b","version":"1.0.0"},"advisory":{"id":"RUSTSEC-2000-0003"}}]},"warnings":{"unsound":[{"package":{"name":"c","version":"1.0.0"},"advisory":{"id":"RUSTSEC-2000-0002"}}],"yanked":[{"package":{"name":"d","version":"1.0.0"},"advisory":null}]}}
JSON
[ "$(python3 "$repo_root/scripts/security-bump-cargo-report.py" "$tmp/audit.json" "$tmp/deny.toml" | tr '\n' ' ')" = 'b@1.0.0 d@1.0.0 ' ]
# A policy file that does not parse, or whose ignore list is not a list of
# ids, is refused rather than read as "nothing accepted".
for bad in 'not [toml' '[advisories]
ignore = "RUSTSEC-2000-0001"' '[advisories]
ignore = [{ reason = "no id" }]'; do
    printf '%s\n' "$bad" > "$tmp/deny.toml"
    if python3 "$repo_root/scripts/security-bump-cargo-report.py" "$tmp/audit.json" "$tmp/deny.toml" > /dev/null 2>&1; then
        echo "security bump test: malformed deny.toml was accepted: $bad" >&2
        exit 1
    fi
done

echo 'GIWRI Cargo security remediation mock tests passed.'
