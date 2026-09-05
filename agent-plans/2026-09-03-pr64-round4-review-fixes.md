# Plan: PR #64 round-4 review resolutions — file-valued Capture sources, reserved Publish destinations, and walk hygiene

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Close the two behavioural gaps round four of the PR #64 review confirmed at the boundary crossings — an explicit Capture source that names a regular file is descended as though it were a directory, and safe Publish never consults the engine-reserved name vocabulary before it inspects or creates a destination — and then three smaller hygiene items: a dependency-alias invariant nothing enforces, a kernel-witness test that passes vacuously without its witness, and re-exports of descriptor-walk implementation types no public signature needs.

**Consumes:** `docs/boundary-summon-semantics.md` §4 (a Capture Summon produces one `tree` or `file` slot matching the captured source kind), §5 line 156 (`.giwri`, `.git` and other engine-reserved paths are invalid Publish destinations) and §5.1 (one reserved-name vocabulary applied at a stated depth; the operator-anchored reading refuses it at every depth); `giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS` as the single vocabulary both crossings read.

**Does not implement:** slot-kind projection for a file-valued Capture Summon (the authored surface's `file` slot); merge and force Publish, which do not exist on this branch; any widening of the Capture pattern grammar; any change to the region/line coverage gates.

## 1. Tests first (red)

- [x] `capture_walk`: `preserve_subtree` over a regular-file source preserves a one-entry tree holding exactly that file, with the executable bit carried, and nothing of its siblings.
- [x] `capture_walk`: `preserve_subtree` over a regular-file source the boundary does not take preserves the empty tree rather than the file.
- [x] `capture_walk`: `preserve_subtree` over a symbolic-link source is a typed refusal naming the source, and never the bytes it aliases.
- [x] `capture_walk`: `preserve_subtree` over a nested file source (`src/lib.rs`) preserves the one-entry tree, proving the parent chain is still descended one no-follow component at a time.
- [x] `capture`: `capture_within` over a file source records one ordinary observation whose tree is that one-entry tree.
- [x] `publish`: safe tree Publish refuses a destination beneath an existing `.git`, an absent `.giwri`, and a nested reserved name, before anything is inspected or created; a destination whose name merely contains a reserved name as a substring still publishes.
- [x] `publish`: the same four cases for bare-file Publish.
- [x] `anchored_walk`: the `openat2` agreement comparison reports whether it compared, so the skip arm is walked on every host and the agreement is asserted directly where a witness exists.

## 2. Descriptor-anchored file-valued Capture sources (DAW-F1)

- [x] Resolve the final source component with `inspect` on the held parent descriptor rather than descending it unconditionally; keep the parent chain's no-follow descent unchanged.
- [x] Preserve the selected one-entry tree for a regular-file source through the walk's own `observe`, so the file's kind, mode bit, and refusals stay the walk's single implementation.
- [x] Add the typed refusal for a source that is neither a directory nor a regular file, and state in `docs/boundary-summon-semantics.md` §4 what a file-valued source preserves and why an alias-valued one is refused.

## 3. Reserved Publish destinations (PRI-S1)

- [x] Refuse an engine-reserved destination segment in the one destination-spelling gate both safe Publish shapes already pass through, before the anchor is opened.
- [x] Consume `ENGINE_RESERVED_CAPTURE_SEGMENTS` directly rather than restating the names.

## 4. Hygiene (DAW-M1, DAW-M3, PRI-M1, DAW-M2)

- [x] Enforce the dual-alias invariant in `scripts/architecture-check.sh`: the workspace's two declarations of the platform crate must name one package at one version.
- [x] Make the `openat2` agreement test skip explicitly and assert agreement directly.
- [x] Narrow the crate-root re-exports to the types public signatures actually carry.
- [x] Rewrite the `capture_walk` determinism paragraph to describe the descriptor-backed operations the module actually performs.

## 5. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh`
- [x] Snapshot the work and clean the worktree's build tree.
