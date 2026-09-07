#!/usr/bin/env bash
# One home for the plan-review tooling's two repository-local fingerprints
# (agent-plans/2026-08-29-plan-review-process-plan.md §3.1 and §3.4), shared
# by scripts/verify-plan-review.sh and scripts/plan-review-add-round.sh so
# the two cannot disagree about what bytes a hash names.
#
# Both fingerprints are review-tool integrity/freshness values over exact
# bytes. Neither is a GIWRI `ContentDigest`, neither uses GIWRI's canonical
# semantic encoding, and neither replaces the ordinary raw-byte
# `file-content` identity GIWRI assigns when it later harvests one of these
# files. They answer "did these stored bytes change?", nothing more.
#
# This file is sourced, not executed. It defines functions and does nothing
# else, so it must not set shell options or read arguments: its callers own
# both.

# SHA-256 of standard input, as 64 lowercase hex characters. GNU coreutils
# spells the tool `sha256sum`; the fallback covers hosts that ship only
# `shasum`.
plan_review_sha256() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum | cut -c1-64
  else
    shasum -a 256 | cut -c1-64
  fi
}

# The narrow review-content normalization (§3.4). It ignores exactly three
# pieces of mechanical execution bookkeeping and nothing else:
#
#   1. the value of the top-level `**Status:**` metadata line;
#   2. the checklist marker state, `- [ ]` versus `- [x]`;
#   3. the exact `_(deferred)_` marker attached to an existing checklist item.
#
# Changed prose, added or removed checklist items, reordered requirements,
# changed commands, scope, tests, or non-goals all survive normalization and
# therefore change the review-content hash, which is the point: they need a
# new review round. A reasoned variant such as `_(deferred: because ...)_`
# is content, not the marker, and is deliberately not stripped.
plan_review_normalize() {
  sed -E \
    -e 's/^\*\*Status:\*\* .*$/**Status:**/' \
    -e '/^[[:space:]]*- \[[ xX]\] /{ s/^([[:space:]]*- )\[[ xX]\] /\1[ ] /; s/[[:space:]]*_\(deferred\)_//g; }'
}

# `sha256:`-less hex of the exact plan bytes (`plan.content_hash`).
plan_review_content_hash() {
  plan_review_sha256 < "$1"
}

# Hex of the normalized plan bytes (`plan.review_content_hash`).
plan_review_review_content_hash() {
  plan_review_normalize < "$1" | plan_review_sha256
}
