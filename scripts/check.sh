#!/usr/bin/env bash
set -euo pipefail

./scripts/architecture-check.test.sh
./scripts/architecture-check.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
./scripts/coverage.sh
