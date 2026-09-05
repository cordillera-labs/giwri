# Plan: Resolve the PR #66 round-2 review findings across merge/force Publish and the duplication judge

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Close the check-then-use windows the displacing Publish path still carries (one held destination
descriptor from pre-flight through preservation, apply and rollback), make the mutation engine's ordering,
ownership witness, cleanup accounting and residue discovery say what actually happened, put destination-ancestor
creation under an unwind, carry the whole transition through the `why boundary` surface, take every path-bearing
record member through the one canonical path codec, and repair four classification and reporting defects in the
duplication governance judge.

**Consumes:** the boundary-execution fix wave merged in step 0 — the canonical path codec in `record_encoding.rs`,
the held-anchor `preserve_anchored_at` walk, and the shared `approach` prologue that now refuses reserved
destination spellings for every publication mode.

**Does not implement:** any change to the record schema's member set or vocabulary, the sandbox-selection and
capture-anchoring work that arrived with the merge, or the safe-Publish creation path's semantics.

## 1. Tests first — the behaviours each finding claims are absent

- [x] `publish.rs`: a destination renamed to a symbolic link between pre-flight and apply is refused or contained,
      never mutated through the swapped name (PMR-S1/FPM-F4).
- [x] `publish_mutation.rs`: a force and a merge transition that turn a populated directory into a file and into a
      symbolic link both apply cleanly (FPM-F1).
- [x] `publish_mutation.rs`: a settlement removal the host refuses is reported as residue rather than silence, and a
      same-content occupant with a different execute bit — and a same-content impostor at a displaced staging name —
      is left in place (PMR-F1/FPM-F3/PUB-F1).
- [x] `publish.rs`: residue nested under a child directory of the destination is discovered and reported
      destination-relative (PMR-M1).
- [x] `publish.rs`: an absent nested destination whose apply fails leaves no created ancestors behind (PUB-M2).
- [x] `publish_mutation.rs`: rollback classification of a replaced-occupant refusal survives a reworded message
      (PUB-M1).
- [x] `publish.rs`: an Applied outcome whose only content is pre-existing residue is not a mutation (FPM-M2).
- [x] `why_execution_command.rs`: a force outcome and a merge outcome both render and serialize their replaced,
      removed, residue, conflict, displaced, preserved and merged facts (FPM-M1).
- [x] `anchored_walk.rs`: a directory created under a restrictive umask still lands at 0755 (DACT-F1).
- [x] `record_encoding.rs` / `publish.rs`: a non-UTF-8 path round-trips through every path-bearing record member,
      collisions and refusals included (PMR-M2).
- [x] `scripts/duplication.test.sh`: `cfg(not(test))` modules stay production, separately declared and inline
      (GDC-M1); a clone inside a test module that follows an earlier gated item is test code (GDC-M2); an invalid or
      legacy baseline fails (GOV-M1); an unreadable source fails (GOV-M2); a path carrying control characters and a
      fence delimiter is rendered escaped (GOV-S1); an absolute-only rise does not claim the percentage rose
      (WDG-F1).

## 2. The path codec, applied everywhere a record names a path

- [x] Expose one path value/member pair from `record_encoding.rs` and rewrite the array codec in terms of it.
- [x] Take `Collision`, `Refusal`, `MergeConflict` and `DestinationEvidence` through it.

## 3. The held destination descriptor

- [x] Let the pre-flight descent outlive `place_all`, and obtain the destination's descriptor from its held parent.
- [x] Preserve through `preserve_anchored_at` on that descriptor, and hand the same descriptor to `Apply`.
- [x] Delete `open_destination`.

## 4. The mutation engine

- [x] Order descendant removals of a collapsing directory before the ancestor's replacement (FPM-F1).
- [x] Settle deepest staging first, strengthen the ownership witness, and record refused removals as residue
      (PMR-F1/FPM-F3/PUB-F1).
- [x] Make residue discovery a recursive anchored walk (PMR-M1).
- [x] Give the replaced-occupant race a typed signal and classify rollback by it (PUB-M1).

## 5. Destination ancestors under an unwind (PUB-M2)

- [x] Carry the ancestor chain's descriptors and freshly created steps out of `reach`.
- [x] Unwind them when the apply rolled back, and report what could not be unwound.

## 6. The reporting surfaces

- [x] Derive `mutated()` from created/replaced/removed alone (FPM-M2).
- [x] Share one transition-facts conversion between the publish payload and `why boundary` (FPM-M1).

## 7. `create_directory` and the umask (DACT-F1)

- [x] Apply 0755 to the fresh directory's own descriptor, leaving the already-present branch alone.

## 8. The duplication judge

- [x] Reject negated `cfg` predicates (GDC-M1).
- [x] Keep scanning gates after a non-module gated item (GDC-M2).
- [x] Fail on a present-but-unreadable or legacy baseline outside `--update` (GOV-M1).
- [x] Fail when a scanned source cannot be read (GOV-M2).
- [x] Render report paths escaped (GOV-S1).
- [x] Report percentage and absolute causes independently (WDG-F1).

## 9. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh`
- [x] Snapshot, then `cargo clean`.
