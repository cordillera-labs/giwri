#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# The hook is a prefix of this gate by construction: scripts/pre-commit.sh
# runs first, then everything that needs a build. A checkout without the
# hook installed says so here, where the gate begins, rather than discovering
# it at the first blocked pull request; scripts/bootstrap-dev.sh installs it.
if [ "$(git config --get core.hooksPath || true)" != ".githooks" ]; then
    echo "WARNING: core.hooksPath is not .githooks, so the pre-commit hook is not installed in this checkout." >&2
    echo "         Run scripts/bootstrap-dev.sh, or: git config core.hooksPath .githooks" >&2
fi

# --all: the hook runs a witness harness only when its subject changed, which
# is a hook-time economy and not a narrowing of what the repository is held
# to. The gate runs every one of them, and the hook's own witness after.
# A gate build is thrown away: the worktree it runs in is disposable, and
# CLAUDE.md obliges an agent to `cargo clean` once its revision is recorded.
# Incremental compilation buys nothing against a build nobody will extend, and
# `target/*/incremental` is a large fraction of what the tree costs — which is
# what fails a gate mid-run when the volume is tight, with errors that do not
# say "no space". A developer running this repeatedly can set
# CARGO_INCREMENTAL=1 in the environment to get it back.
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"

bash ./scripts/pre-commit.sh --all
bash ./scripts/pre-commit.test.sh
bash ./scripts/ci-classify.test.sh
cargo clippy --workspace --all-targets --all-features -- -D warnings
bash ./scripts/require-git-floor.sh
cargo test --workspace --all-features
./scripts/coverage.sh
