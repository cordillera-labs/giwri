#!/bin/sh
# Keep Cargo's output as retry feedback and classify its ordinary failure.
set -u
work=$1
report=$2
cd "$work" || exit 2
# Keep Rust's debug artifacts lean: the target directory is kept in a cache,
# and every generation of it takes space until it is pruned.
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
cargo build --workspace --all-features > "$report" 2>&1
status=$?
if [ "$status" -eq 0 ]; then
  # Nested CLI tests exercise the real Linux sandbox. In this test Waking the
  # helper must exist at GIWRI's packaged path inside the namespace, where the
  # host's /usr/lib tree is intentionally absent.
  if [ -n "${GIWRI_TEST_SANDBOX_HELPER_DEST:-}" ]; then
    cargo build -p giwri-sandbox --bin giwri-sandbox-helper >> "$report" 2>&1
    status=$?
    if [ "$status" -eq 0 ]; then
      helper="${CARGO_TARGET_DIR:-target}/debug/giwri-sandbox-helper"
      helper_dir=${GIWRI_TEST_SANDBOX_HELPER_DEST%/*}
      mkdir -p "$helper_dir" && cp "$helper" "$GIWRI_TEST_SANDBOX_HELPER_DEST" || status=$?
    fi
  fi
fi
if [ "$status" -eq 0 ]; then
  # Two tests need a file owned by the host's root. The sandbox maps only the
  # payload's own user, so there is none here; CI runs them.
  cargo test --workspace --all-features -- --test-threads=4 \
    --skip a_helper_the_host_confines_is_selected_without_a_trust_warning \
    --skip a_confined_sandbox_accepts_a_root_owned_untouchable_file \
    >> "$report" 2>&1
  status=$?
fi
case "$status" in
  0) exit 0 ;;
  1|101) exit 1 ;;
  *) exit "$status" ;;
esac
