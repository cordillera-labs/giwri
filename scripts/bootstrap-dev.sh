#!/usr/bin/env bash
set -euo pipefail

if ! command -v rustup >/dev/null 2>&1; then
  echo "rustup is required: https://rustup.rs" >&2
  exit 2
fi

# The duplication check runs jscpd, which ships as an npm-distributed binary
# pinned by this repository's package-lock.json. Node is a host requirement
# beside rustup rather than something CI discovers it is missing.
if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
  echo "node and npm are required (node >= 18) for scripts/duplication.sh" >&2
  echo "On Ubuntu: sudo apt install nodejs npm" >&2
  exit 2
fi

# Git is a host requirement with a floor, for the reason require-git-floor.sh
# gives; scripts/coverage.sh asks the same question before it builds anything.
bash "$(dirname "${BASH_SOURCE[0]}")/require-git-floor.sh"

rustup toolchain install stable --profile minimal --component rustfmt,clippy,llvm-tools-preview
rustup override set stable

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  cargo install cargo-llvm-cov --locked
fi

npm ci --ignore-scripts --prefix "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

git config core.hooksPath .githooks

echo "GIWRI development tooling installed. Pre-commit hooks are active."
