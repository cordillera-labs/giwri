#!/usr/bin/env bash
# One home for the plan-review tooling's two repository-local fingerprints
# (agent-plans/2026-08-29-plan-review-process-plan.md §3.1 and §3.4), shared
# by scripts/verify-plan-review.sh and scripts/plan-review-add-round.sh so
# the two cannot disagree about what bytes a hash names. It is also the one
# home of the review-history heading expression, which the verifier's layout
# check and the review-content cut both use, so the two cannot disagree
# about where the strippable section starts.
#
# The review-content fingerprint has one definition
# (agent-plans/2026-09-24-plan-review-tooling-gaps.md §2.1): the lines of
# the plan above its review-history heading, normalized for execution and
# approval bookkeeping, with trailing blank lines removed. It covers exactly
# what the executor reads, so recording a round in the review history, or
# approving the plan, never invalidates the review.
#
# Both fingerprints are review-tool integrity/freshness values over exact
# bytes. Neither is a GIWRI `ContentDigest`, neither uses GIWRI's canonical
# semantic encoding, and neither replaces the ordinary raw-byte
# `file-content` identity GIWRI assigns when it later harvests one of these
# files. They answer "did these stored bytes change?", nothing more.
#
# This file is sourced, not executed. It defines functions and one constant
# and does nothing else, so it must not set shell options or read
# arguments: its callers own both.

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

# The narrow review-content normalization (§3.4, and §2.1 of the
# tooling-gaps plan). It ignores exactly these pieces of execution and
# approval bookkeeping and nothing else:
#
#   1. the value of a `**Status:**` metadata line (the line itself stays);
#   2. a whole line that begins `**Approved:**` or `**Branch:**`, the
#      lifecycle lines a tracker writes after review;
#   3. the checklist marker state, `- [ ]` versus `- [x]`;
#   4. the exact `_(deferred)_` marker attached to an existing checklist item.
#
# Changed prose, a changed `**Scope:**`, added or removed checklist items,
# reordered requirements, changed commands, tests, or non-goals all survive
# normalization and therefore change the review-content hash, which is the
# point: they need a new review round. A reasoned variant such as
# `_(deferred: because ...)_` is content, not the marker, and is
# deliberately not stripped.
plan_review_normalize() {
  sed -E \
    -e '/^\*\*(Approved|Branch):\*\*/d' \
    -e 's/^\*\*Status:\*\* .*$/**Status:**/' \
    -e '/^[[:space:]]*- \[[ xX]\] /{ s/^([[:space:]]*- )\[[ xX]\] /\1[ ] /; s/[[:space:]]*_\(deferred\)_//g; }'
}

# Removes trailing blank (whitespace-only) lines from standard input.
plan_review_trim_trailing_blank() {
  awk '/^[[:space:]]*$/ { held = held $0 "\n"; next } { printf "%s", held; held = ""; print }'
}

# The plan's review-history heading. A line is the heading when it is this
# text followed only by optional trailing whitespace.
PLAN_REVIEW_HISTORY_HEADING='## Review history'

# Line numbers (one per line) of every review-history heading in file $1.
# Prints nothing when there is none.
plan_review_history_heading_lines() {
  { grep -nxE "${PLAN_REVIEW_HISTORY_HEADING}[[:space:]]*" "$1" || true; } | cut -d: -f1
}

# Every line of plan file $1 above its first review-history heading. A plan
# without the heading is printed whole; the layout check refuses such a plan
# wherever freshness is consulted.
plan_review_above_history() {
  local first
  first="$(plan_review_history_heading_lines "$1" | sed -n 1p)"
  if [[ -z "${first}" ]]; then
    cat "$1"
    return
  fi
  head -n "$((first - 1))" "$1"
}

# `sha256:`-less hex of the exact plan bytes (`plan.content_hash`).
plan_review_content_hash() {
  plan_review_sha256 < "$1"
}

# `sha256:`-less hex of `plan.review_content_hash` for plan file $1: the
# lines above the review-history heading, normalized, with trailing blank
# lines removed.
plan_review_review_content_hash() {
  plan_review_above_history "$1" | plan_review_normalize | plan_review_trim_trailing_blank | plan_review_sha256
}
