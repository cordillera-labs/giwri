#!/usr/bin/env bash
set -euo pipefail

bash ./scripts/architecture-check.test.sh
bash ./scripts/architecture-check.sh
bash ./scripts/duplication.test.sh
bash ./scripts/duplication.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
./scripts/coverage.sh
