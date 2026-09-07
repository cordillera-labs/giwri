#!/usr/bin/env bash
set -euo pipefail

# The fast head of scripts/check.sh, and what .githooks/pre-commit runs:
# repository rules, the duplication check (with its witness), and formatting.
# Whole-tree checks, so both sides of a clone are seen, which means the
# WORKING TREE is judged, not the index: a partially staged change is judged
# against files it does not include. No cargo build, so it costs seconds;
# `--no-verify` is the documented bypass, and CI is the authority
# regardless (docs/engineering-rules.md).

cd "$(dirname "${BASH_SOURCE[0]}")/.."

bash ./scripts/alias-check.test.sh
bash ./scripts/rules-check.test.sh
bash ./scripts/rules-check.sh
bash ./scripts/duplication.test.sh
bash ./scripts/duplication.sh
cargo fmt --all --check
