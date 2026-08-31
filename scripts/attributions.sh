#!/usr/bin/env bash
set -euo pipefail

# Generates the third-party license attribution bundle from the dependency
# graph, into THIRD-PARTY-LICENSES.txt at the repo root. This is the attribution
# obligation of the permissive licenses the crates carry (see docs and
# deny.toml); the package includes it, and a release should ship it.
#
# The accepted-license set is packaging/about/about.toml, kept in lockstep with
# deny.toml's allow-list.

cd "$(dirname "${BASH_SOURCE[0]}")/.."

if ! command -v cargo-about >/dev/null 2>&1; then
    echo "cargo-about is not installed; run: cargo install cargo-about --version "=0.6.6" --locked" >&2
    exit 1
fi

cargo about generate \
    --config packaging/about/about.toml \
    packaging/about/about.hbs \
    --output-file THIRD-PARTY-LICENSES.txt

echo "wrote THIRD-PARTY-LICENSES.txt" >&2
