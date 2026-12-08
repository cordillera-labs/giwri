#!/bin/sh
# Keep Cargo's output as retry feedback and classify its ordinary failure.
set -u
work=$1
report=$2
cd "$work" || exit 2
cargo build --workspace --all-features > "$report" 2>&1
status=$?
if [ "$status" -eq 0 ]; then
  cargo test --workspace --all-features >> "$report" 2>&1
  status=$?
fi
case "$status" in
  0) exit 0 ;;
  1|101) exit 1 ;;
  *) exit "$status" ;;
esac
