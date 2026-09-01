#!/usr/bin/env bash
set -euo pipefail

# Repository-specific lints with type information, one tier above
# architecture-check.sh. The lint library lives in lints/giwri_lints under its
# own pinned nightly toolchain; this gate runs it across the whole workspace
# with warnings denied. Sanctioned exceptions are spelled in source as
#   #[cfg_attr(dylint_lib = "giwri_lints", allow(<lint>))]
# beside a justification comment.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# What this gate needs from the host, checked before it is needed.
#
# `cargo dylint` builds a rustc driver, and that build reaches openssl-sys,
# which finds OpenSSL through pkg-config. A host missing either answers with
# two hundred lines of build-script output whose operative sentence — that
# pkg-config could not be found — is somewhere in the middle. That failure has
# already cost a full CI cycle to read once. Naming the missing package here
# costs one line instead, and names it the way the host installs it.
missing=()
if ! command -v pkg-config >/dev/null 2>&1; then
    missing+=("pkg-config")
elif ! pkg-config --exists openssl; then
    missing+=("libssl-dev")
fi
if ! cargo dylint --version >/dev/null 2>&1; then
    missing+=("cargo-dylint and dylint-link (cargo install)")
fi

if [ ${#missing[@]} -ne 0 ]; then
    echo "dylint cannot run on this host. Missing: ${missing[*]}" >&2
    echo "On Ubuntu: sudo apt install pkg-config libssl-dev" >&2
    echo "The Cordillera Labs dev bootstrap (setup_scripts/setup-dev.sh) installs both." >&2
    exit 1
fi

cargo dylint --all -- --workspace --all-targets
