#!/usr/bin/env bash
set -euo pipefail

# Purely local adversarial tests: pnpm is replaced by a fake executable and
# the audit registry is never contacted. The actual updater uses the repository
# root in production; GIWRI_SECURITY_BUMP_ROOT isolates this fixture.
repo_root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/project"

cat > "$tmp/bin/pnpm" <<'PNPM'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> "$MOCK_CALLS"
mode="$(cat "$MOCK_MODE")"
if [ "$1" = audit ] && [ "$2" = --json ]; then
    if [ "$mode" = outage ]; then
        echo 'registry unavailable' >&2
        exit 1
    fi
    if [ "$mode" = clean ] || [ -f "$MOCK_PATCHED" ]; then
        echo '{"metadata":{"vulnerabilities":{"high":0,"critical":0}}}'
        exit 0
    fi
    echo '{"metadata":{"vulnerabilities":{"high":1,"critical":0}}}'
    exit 1
fi
if [ "$1" = audit ] && [ "$2" = --fix=update ]; then
    if [ "$mode" = update ]; then touch "$MOCK_PATCHED"; fi
    exit 0
fi
if [ "$1" = audit ] && [ "$2" = --fix ]; then
    if [ "$mode" = override ]; then touch "$MOCK_PATCHED"; fi
    exit 0
fi
if [ "$1" = install ]; then
    exit 0
fi
echo "unexpected mock pnpm arguments: $*" >&2
exit 8
PNPM
chmod +x "$tmp/bin/pnpm"

export PATH="$tmp/bin:$PATH"
export MOCK_MODE="$tmp/mode" MOCK_CALLS="$tmp/calls" MOCK_PATCHED="$tmp/patched"
export GIWRI_SECURITY_BUMP_ROOT="$tmp/project"
export GITHUB_OUTPUT="$tmp/output"
for mode in clean update override unfixable outage; do
    printf '%s\n' "$mode" > "$MOCK_MODE"
    : > "$MOCK_CALLS"
    : > "$GITHUB_OUTPUT"
    rm -f "$MOCK_PATCHED"
    rc=0
    bash "$repo_root/scripts/security-bump-pnpm.sh" > "$tmp/log" 2>&1 || rc=$?
    case "$mode" in
        clean)
            [ "$rc" -eq 0 ]
            grep -q '^unresolved=false$' "$GITHUB_OUTPUT"
            ! grep -q -- '--fix' "$MOCK_CALLS"
            ;;
        update)
            [ "$rc" -eq 0 ]
            grep -q '^unresolved=false$' "$GITHUB_OUTPUT"
            grep -q -- '--fix=update' "$MOCK_CALLS"
            ! grep -q -- 'audit --fix --audit-level' "$MOCK_CALLS"
            ;;
        override)
            [ "$rc" -eq 0 ]
            grep -q '^unresolved=false$' "$GITHUB_OUTPUT"
            grep -q -- 'audit --fix --audit-level' "$MOCK_CALLS"
            ;;
        unfixable)
            [ "$rc" -eq 0 ]
            grep -q '^unresolved=true$' "$GITHUB_OUTPUT"
            grep -q -- 'manual fix required' "$tmp/log"
            ;;
        outage)
            [ "$rc" -ne 0 ]
            ! grep -q -- '--fix' "$MOCK_CALLS"
            [ ! -s "$GITHUB_OUTPUT" ]
            grep -q 'no patch attempted' "$tmp/log"
            ;;
    esac
done
echo 'GIWRI pnpm security remediation mock tests passed.'
