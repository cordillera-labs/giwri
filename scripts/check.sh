#!/usr/bin/env bash
set -euo pipefail

bash ./scripts/architecture-check.test.sh
bash ./scripts/architecture-check.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
./scripts/coverage.sh
