#!/usr/bin/env bash
# Witness which release each ref publishes to, against a stand-in `gh`.
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT
mkdir -p "$tmpdir/bin"
log="$tmpdir/log"
deb="$tmpdir/giwri_0.2.0-1_amd64.deb"
: > "$deb"

# HAS_RELEASE, ORDER and ASSETS state what GitHub already holds.
cat > "$tmpdir/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
case "$1 $2" in
    "release view")
        [ "$HAS_RELEASE" = yes ] || exit 1
        case "$*" in *assets*) printf '%s\n' $ASSETS ;; esac
        ;;
    "api repos/o/r/compare/"*) echo "$ORDER" ;;
    *) printf '%s\n' "$*" >> "$GH_LOG" ;;
esac
GH
chmod +x "$tmpdir/bin/gh"

publish() {
    : > "$log"
    PATH="$tmpdir/bin:$PATH" GH_LOG="$log" GITHUB_REPOSITORY=o/r GITHUB_SHA=abc123 \
        GITHUB_REF="$1" HAS_RELEASE="$2" ORDER="${3:-ahead}" ASSETS="${4:-}" \
        bash "$repo_root/scripts/publish-package-release.sh" "$deb" > "$tmpdir/out" 2>&1
}
fail() { echo "FAIL: $1" >&2; cat "$tmpdir/out" "$log" >&2; exit 1; }
logged() { grep -qE -- "$1" "$log" || fail "expected a call matching: $1"; }
silent() { ! grep -qE -- "$1" "$log" || fail "unexpected call matching: $1"; }

publish refs/heads/main no || fail "the first main build publishes"
logged '^release create continuous .*--target abc123 .*--prerelease'
silent '--latest( |$)'

publish refs/heads/main yes ahead 'giwri_0.1.0-1_amd64.deb giwri_0.2.0-1_amd64.deb' \
    || fail "a later main build replaces the first"
logged '^release upload continuous .*--clobber'
logged '^release delete-asset continuous giwri_0\.1\.0-1_amd64\.deb'
silent 'delete-asset continuous giwri_0\.2\.0'
logged '^api -X PATCH repos/o/r/git/refs/tags/continuous .*sha=abc123.*force=true'
silent '^release create'

publish refs/heads/main yes behind || fail "a rerun of an older revision is not an error"
[ ! -s "$log" ] || fail "a rerun of an older revision must publish nothing"

publish refs/heads/release/0.2 no || fail "a release branch publishes"
logged '^release create release-0\.2 .*--target abc123 .*--latest'
silent '--prerelease'

publish refs/tags/v0.2.0 no || fail "a version tag publishes"
logged '^release create v0\.2\.0 .*--verify-tag'

if publish refs/tags/v0.2.0 yes; then fail "a published version must not be replaced"; fi
[ ! -s "$log" ] || fail "a refused version must change nothing"

if publish refs/heads/feature/x no; then fail "a feature branch has no release"; fi
[ ! -s "$log" ] || fail "a refused ref must change nothing"

echo "GIWRI package release tests passed."
