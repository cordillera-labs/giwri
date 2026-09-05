# Plan: merge-force Publish review fixes

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Repair the verified preservation, placement, rollback, residue, destination-prestate, duplication-ratchet, visibility, and deferral defects in the standalone merge/force Publish implementation while preserving its descriptor-anchored safety model.
**Does not implement:** authored destructive Publish modes, cross-process staging cleanup, or a change to any coverage or architecture gate.

## 1. Tests first

- [x] Add deterministic mutation-seam tests for a preserved occupant replaced before displacement and a placed occupant replaced before rollback; both terminalize ambiguous and leave the concurrent node intact.
- [x] Change residue tests to prove unknown staging-shaped nodes are reported and retained, including staging-name collision refusal.
- [x] Preserve absent destinations as absence before creating their root or ancestors; existing coverage exercises the rollback-to-absence transition.
- [x] Extend the duplication-ratchet test for absolute production duplicate lines.

## 2. Safety mechanisms

- [x] Capture and verify node identity through held parent descriptors before displacement, settling, and rollback removal; restrict recursive directory removal to attributable nodes.
- [x] Preserve a destination before creating its missing root or ancestors, recording absence truthfully.
- [x] Remove cross-process residue deletion and make collisions name the residue an operator must inspect.

## 3. Surface tightening and records

- [x] Make mode resolution exhaustive, narrow non-consumer walk exports, add required invariant documentation, add the deferred entry status, and strengthen/re-record the duplication baseline.

## 4. Validation and handoff

- [x] Run the required lint and full check gates without weakening gates.
- [x] Create focused history entries with the requested attribution trailer, clean this worktree's build artifacts, publish the branch, and post the requested PR summary. _(verified 2026-09-04: PR #66 published with its summary; worktree artifacts since cleaned.)_
