#!/usr/bin/env bash
# Download one pinned official Claude Code build to /tmp/package/claude.
set -euo pipefail
version=2.1.334
sha512=yTE0god52MSUmvLiIasNaY2H3ZRaeP5Utdke0WhmmrZA4QrekCh8ZvzYCDRaYSBNFCwbsAOtz4i7cWrbQH5EHw==
curl -fsSL -o /tmp/claude.tgz "https://registry.npmjs.org/@anthropic-ai/claude-code-linux-x64/-/claude-code-linux-x64-$version.tgz"
printf '%s  /tmp/claude.tgz\n' "$(printf %s "$sha512" | base64 -d | od -An -v -tx1 | tr -d ' \n')" | sha512sum --check --status
tar -xzf /tmp/claude.tgz -C /tmp package/claude
rm /tmp/claude.tgz
# The official build names the usual loader path, which a Nix userspace lacks;
# bash names the one it has.
loader=$(grep -a -m 1 -o '/nix/store/[[:alnum:]._+-]*/lib/ld-linux-x86-64[.]so[.]2' "$(readlink -f "$(command -v bash)")" | head -n 1)
test -x "$loader"
ln -s "$loader" /lib64/ld-linux-x86-64.so.2
