#!/usr/bin/env bash
# Keep a source copy beside a cached Cargo target, so Cargo can trust it.
#
#   warm-sources.sh sync WORK CACHE   bring CACHE/src up to date with WORK
#   warm-sources.sh record CACHE      after building, record what was built
#
# Cargo rebuilds a crate whose files are newer than its output. Every Waking
# gets freshly timed files, so a cached target alone still rebuilds the whole
# workspace. Here an unchanged file keeps its time and a changed one gets the
# present.
#
# That is only sound while CACHE/src is what the target was built from. When
# two Wakings use one cache at once, the later one's writes are laid over the
# earlier one's, which can leave one's source beside the other's output. The
# record tells: if the copy is not the one the last writer built, every file is
# made new and Cargo rebuilds the workspace, keeping only its dependencies.
set -euo pipefail

listing() {
    (cd "$1" && find . -type f -printf '%p %T@\n' | LC_ALL=C sort)
}

case "$1" in
    sync)
        work=$2 cache=$3
        mkdir -p "$cache/src"
        if ! listing "$cache/src" | cmp -s - "$cache/sources"; then
            find "$cache/src" -type f -exec touch {} +
        fi
        rsync -rlpc --delete --chmod=u+w "$work"/ "$cache/src/"
        ;;
    record)
        listing "$2/src" > "$2/sources"
        ;;
    *)
        echo "usage: warm-sources.sh sync WORK CACHE | record CACHE" >&2
        exit 2
        ;;
esac
