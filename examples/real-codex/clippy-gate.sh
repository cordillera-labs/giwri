#!/bin/sh
# Keep Clippy's output as retry feedback and classify its ordinary failure.
set -u
work=$1
report=$2
cd "$work" || exit 2
export CARGO_PROFILE_DEV_DEBUG=0
cargo clippy --workspace --all-targets --all-features -- -D warnings > "$report" 2>&1
status=$?
case "$status" in
  0) exit 0 ;;
  1|101) exit 1 ;;
  *) exit "$status" ;;
esac
