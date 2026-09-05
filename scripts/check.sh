#!/usr/bin/env bash
set -euo pipefail

bash ./scripts/alias-check.test.sh
bash ./scripts/rules-check.test.sh
bash ./scripts/rules-check.sh
bash ./scripts/duplication.test.sh
bash ./scripts/duplication.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
./scripts/coverage.sh
