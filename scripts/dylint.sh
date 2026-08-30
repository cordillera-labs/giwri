#!/usr/bin/env bash
set -euo pipefail

# Repository-specific lints with type information, one tier above
# architecture-check.sh. The lint library lives in lints/giwri_lints under its
# own pinned nightly toolchain; this gate runs it across the whole workspace
# with warnings denied. Sanctioned exceptions are spelled in source as
#   #[cfg_attr(dylint_lib = "giwri_lints", allow(<lint>))]
# beside a justification comment.

cd "$(dirname "${BASH_SOURCE[0]}")/.."
cargo dylint --all -- --workspace --all-targets
