#!/usr/bin/env bash
# Witness when test files go to memory, and that a run leaves none behind.
# Stand-ins for the host probes decide what each case's /dev/shm looks like.
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/shm"

cat > "$work/bin/stat" <<'S'
#!/usr/bin/env bash
echo "$FS"
S
cat > "$work/bin/df" <<'S'
#!/usr/bin/env bash
printf 'Avail\n%s\n' "$FREE_MB"
S
cat > "$work/bin/python3" <<'S'
#!/usr/bin/env bash
[ "$XATTR" = yes ]
S
# A mount that refuses to run programs is stood in for by a program that never
# becomes executable.
real_chmod="$(command -v chmod)"
cat > "$work/bin/chmod" <<S
#!/usr/bin/env bash
case "\$EXEC \$*" in "no "*/probe) exit 0 ;; esac
exec "$real_chmod" "\$@"
S
"$real_chmod" +x "$work"/bin/*

fail() { echo "FAIL: $1" >&2; cat "$work/err" >&2; exit 1; }

# choose [NAME=VALUE...]: the helper's answer, on a host that qualifies unless
# an argument says otherwise.
choose() {
    env -u TMPDIR PATH="$work/bin:$PATH" GIWRI_TEST_MEMORY_ROOT="$work/shm" \
        FS=tmpfs FREE_MB=99999 XATTR=yes EXEC=yes "$@" \
        bash "$repo_root/scripts/test-tmpdir.sh" "$$" 2> "$work/err"
}
falls_back() {
    local why="$1"; shift
    [ -z "$(choose "$@")" ] || fail "expected the ordinary directory: $why"
    grep -q -- "$why" "$work/err" || fail "expected the reason: $why"
    [ -z "$(ls -A "$work/shm")" ] || fail "a refused choice left something behind: $why"
}

chosen="$(choose)"
case "$chosen" in "$work"/shm/giwri-tests.$$.*) ;; *) fail "expected memory, got '$chosen'" ;; esac
[ "$(command stat -c %a "$chosen")" = 700 ] || fail "the directory is private"
rm -rf "$chosen"

falls_back 'not a tmpfs' FS=ext2/ext3
falls_back 'MB free' FREE_MB=47
falls_back 'extended attributes' XATTR=no
falls_back 'does not run programs' EXEC=no
falls_back 'not a writable directory' GIWRI_TEST_MEMORY_ROOT="$work/absent"
falls_back 'TMPDIR is already set' TMPDIR=/somewhere

# A run that was killed cannot clean up, so the next one does; a live run's
# directory is not its to touch.
bash -c 'exit 0' & dead=$!
wait "$dead"
mkdir -p "$work/shm/giwri-tests.$dead.a/closed" "$work/shm/giwri-tests.$$.live"
chmod 0 "$work/shm/giwri-tests.$dead.a/closed"
rm -rf "$(choose)"
[ ! -e "$work/shm/giwri-tests.$dead.a" ] || fail "a dead run's directory is swept"
[ -d "$work/shm/giwri-tests.$$.live" ] || fail "a live run's directory is kept"

# coverage.sh removes what it was given, whichever way the run ends.
cat > "$work/bin/cargo" <<'S'
#!/usr/bin/env bash
case "$*" in
    *--version*) ;;
    *report*) ;;
    *) echo "$TMPDIR" > "$SEEN"; mkdir "$TMPDIR/closed"; chmod 0 "$TMPDIR/closed"; exit "$TESTS" ;;
esac
S
chmod +x "$work/bin/cargo"
rm -rf "$work"/shm/*
for tests in 0 1; do
    status=0
    env -u TMPDIR PATH="$work/bin:$PATH" GIWRI_TEST_MEMORY_ROOT="$work/shm" FS=tmpfs \
        FREE_MB=99999 XATTR=yes EXEC=yes SEEN="$work/seen" TESTS="$tests" \
        bash "$repo_root/scripts/coverage.sh" > "$work/err" 2>&1 || status=$?
    [ "$status" = "$tests" ] || fail "coverage.sh answers $tests, not $status"
    case "$(cat "$work/seen")" in "$work"/shm/*) ;; *) fail "the tests ran in memory" ;; esac
    [ -z "$(ls -A "$work/shm")" ] || fail "coverage.sh leaves nothing in memory"
done
echo "test temporary directory witnesses passed."
