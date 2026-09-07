#!/usr/bin/env bash
set -euo pipefail

bash ./scripts/agent-instructions-check.test.sh
bash ./scripts/agent-instructions-check.sh
bash ./scripts/alias-check.test.sh
bash ./scripts/rules-check.test.sh
bash ./scripts/rules-check.sh
bash ./scripts/ci-classify.test.sh
bash ./scripts/duplication.test.sh
bash ./scripts/duplication.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
bash ./scripts/require-git-floor.sh
cargo test --workspace --all-features
./scripts/coverage.sh
