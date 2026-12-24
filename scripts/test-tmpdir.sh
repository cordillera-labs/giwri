#!/usr/bin/env bash
# Usage: test-tmpdir.sh OWNER_PID
#
# Makes a private directory in memory for test files and prints its path. When
# this host cannot offer one, prints nothing, says why on standard error, and
# the caller keeps the ordinary temporary directory: slower, never less strict.
#
# The tests sync thousands of times, which on a runner with slow storage turned
# an eight-minute coverage job into forty.
#
# The caller removes the directory. One that was killed cannot, and memory held
# on a persistent runner stays held, so each call first sweeps the directories
# of owners that are gone.
set -euo pipefail

owner="$1"
root="${GIWRI_TEST_MEMORY_ROOT:-/dev/shm}"
# The library tests held at most 10 MB at once when measured; a container's
# default /dev/shm is 64 MB.
minimum_mb=48

ordinary() {
    echo "test files stay in the ordinary temporary directory: $1" >&2
    exit 0
}

[ -z "${TMPDIR:-}" ] || ordinary "TMPDIR is already set"
{ [ -d "$root" ] && [ -w "$root" ]; } || ordinary "$root is not a writable directory"
[ "$(stat -f -c %T "$root")" = tmpfs ] || ordinary "$root is not a tmpfs"

for left in "$root"/giwri-tests.*; do
    [ -O "$left" ] || continue
    pid="${left#"$root"/giwri-tests.}"
    [ ! -e "/proc/${pid%%.*}" ] || continue
    chmod -R u+rwX "$left" && rm -rf "$left"
done

free_mb="$(df --output=avail -BM "$root" | tail -n 1 | tr -dc '0-9')"
[ "$free_mb" -ge "$minimum_mb" ] ||
    ordinary "$root has ${free_mb} MB free, below ${minimum_mb}"

directory="$(mktemp -d "$root/giwri-tests.$owner.XXXXXX")"
# The cache tests set user.* attributes, which older kernels refuse on a tmpfs.
if ! python3 -c 'import os, sys; os.setxattr(sys.argv[1], "user.giwri", b"1")' "$directory" 2>/dev/null; then
    rmdir "$directory"
    ordinary "$root refuses extended attributes"
fi
# Many tests write a stand-in program and run it, which a container's /dev/shm
# commonly forbids.
printf '#!/bin/sh\n' > "$directory/probe"
chmod +x "$directory/probe"
if ! "$directory/probe" 2>/dev/null; then
    rm -rf "$directory"
    ordinary "$root does not run programs"
fi
rm "$directory/probe"
echo "test files are in memory: $directory (${free_mb} MB free)" >&2
echo "$directory"
