# Plan: Residual PR #66 confirmation-round findings — atomic ownership, honest creation, and truthful classification

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Closes the two confirmed Critical cross-writer races in the displacing-Publish mutation lifecycle by replacing every check-then-act ownership proof with an *exchange-acquire* protocol: the contested name is taken under a private name of this attempt's own in one atomic kernel operation, proved through a descriptor on that private name, and only then acted on. Adds the Linux `RENAME_EXCHANGE` primitive behind a probe-and-fallback dispatch of the shape the repository already uses for `openat2`, with an honest degraded path that reports retained entries and ambiguity rather than silent success. Also: records completed displacement in the ledger before its verification, gives placed directories the identity proof placed leaves already have, makes directory creation report the destination it established, keeps the typed Publish outcome through summary rendering, projects unresolved refusals into the reporting surface, and teaches the duplication judge to evaluate `cfg` predicates and reject non-finite baselines.

**Consumes:** `agent-plans/2026-09-03-merge-force-publish.md` (the displacement lifecycle this hardens), the descriptor-anchored walk from the boundary-summon slice.

**Does not implement:** the authored `mode` surface for Publish Summons (still deferred), any change to record schemas, and no non-Linux implementation of the exchange primitive — the fallback path is what every other host gets.

## Findings addressed

| Id | Severity | Subject |
| --- | --- | --- |
| PML-S1 | Critical | settle/rollback prove ownership then remove by name |
| PEI-F1 | Critical | `displace` observes the occupant then renames by name |
| FPM-F1 | Major | the completed rename is absent from the ledger until verification succeeds |
| PML-F1 | Major | placed-directory rollback has no identity proof |
| BSE-F1 / CAP-F2 | Major | `create_directory` re-resolves the name and hides an established destination |
| RRC-F1 / RGA-M1 | Major | mixed `cfg` predicates are classified test-only |
| RGA-F1 | Major | any test-gated inline module reclassifies the rest of its file |
| RRC-F2 | Major | a non-finite baseline percentage silently disables the ratchet |
| PEI-M1 / FPM-M1 | Minor | the publish summary dispatches on a keyword string |
| PML-M1 | Minor | `PublishTransition` drops `outcome.unresolved()` |
| PML-M2 / PEI-M2 | Minor | stale module preamble and `is_sound` contract |

## The exchange-acquire protocol

An ownership proof followed by a destructive act on the same *name* is two
operations with a window between them. The protocol removes the window by
making the contested name stop being the name the destructive act addresses:

1. A private, uniquely named placeholder is created in the same held directory.
2. `renameat2(dirfd, contested, dirfd, private, RENAME_EXCHANGE)` swaps them in
   one kernel operation. Whatever occupied the contested name is now under a
   name only this attempt knows; the placeholder stands where it was.
3. The occupant is inspected through that private name at leisure — `fstatat`
   identity and, for a leaf, the content witness.
4. Proven ours: act under the private name. Not ours: exchange back, which
   cannot fail for occupancy because both names exist, and report the entry
   retained.

Where the kernel or the filesystem has no `RENAME_EXCHANGE` — `EINVAL`,
`ENOSYS`, `EOPNOTSUPP` — the attempt falls back to a plain no-replace rename
aside, which is equally atomic in the move but whose restore can be refused by
a name a racer has re-occupied. That case is reported as a retained entry with
its staging path, never as a clean result.

## Implementation checklist

### 1. Tests first — the races, the classifier, and the renderers

- [x] `publish_mutation.rs`: a replacement swapped in after the displacement
      proof is retained rather than displaced, through the `before_displace`
      seam (exchange path).
- [x] `publish_mutation.rs`: the same race on the fallback path reports the
      entry retained and the outcome ambiguous.
- [x] `publish_mutation.rs`: a replacement swapped in after settlement's proof
      is not removed.
- [x] `publish_mutation.rs`: a placed directory replaced before rollback is
      left in place and the rollback is unestablished.
- [x] `publish_mutation.rs`: a displacement whose post-move verification fails
      is still in the ledger, so rollback restores it.
- [x] `anchored_walk.rs`: `exchange_within` performs and reports unsupported.
- [x] `anchored_walk.rs`: `create_directory` under a restrictive umask, and a
      directory replaced between `mkdirat` and the descent, are refused as
      incomplete creations naming the established path.
- [x] `publish.rs`: a post-`mkdirat` failure is `publish_ambiguous` with the
      created path established.
- [x] `scripts/duplication-judge.py`: `any(test, feature=..)`,
      `any(test, not(test))`, `all(test, feature=..)`, nested combinations.
- [x] `scripts/duplication-judge.py`: a gated `mod fixtures` followed by
      production items does not reclassify the rest of the file.
- [x] `scripts/duplication-judge.py`: NaN and Infinity baselines fail without
      `--update`.
- [x] `publish_command.rs`: every `PublishAttemptOutcome` variant's summary
      line, and unresolved refusals in both renderings.

### 2. The exchange primitive and its probe

- [x] `Directory::exchange_within` over `renameat2`/`RENAME_EXCHANGE`, with the
      unsupported errnos reported rather than raised.
- [x] The `Mutations` seam gains `exchange`, so a test can force the fallback.

### 3. The acquire protocol at the three sites

- [x] `acquire`/`release`/`free_contested` in `publish_mutation.rs`.
- [x] `displace` acquires the destination occupant; the acquired private name is
      the staging name.
- [x] `Step::Displaced` is recorded immediately after the move (FPM-F1), with an
      optional identity so a failed verification cannot lose the move.
- [x] `settle` acquires each staged node before removing it.
- [x] Placed-leaf and placed-directory rollback acquire before removing, and a
      placed directory carries the identity it was created with (PML-F1).

### 4. Directory creation states what it established

- [x] `create_directory` reports an incomplete creation, and `place_all` records
      the path before returning the refusal.

### 5. The duplication judge

- [x] A `cfg` predicate parser and evaluator with `test = false`.
- [x] `test_extent` bounded to the gated module's own brace scope.
- [x] `read_baseline` requires finite, non-negative percentages.

### 6. Reporting and documentation

- [x] The typed outcome is kept through `summary_line`.
- [x] `PublishTransition` carries and renders `unresolved`.
- [x] The `publish.rs` preamble and `is_sound`'s contract are rewritten.
- [x] A threat-model paragraph in `docs/boundary-summon-semantics.md`.
- [x] The duplication baseline re-recorded. The ratchet *tightened* — 0.74% to
      0.58% — because the corrected `cfg` evaluation and the scope-bounded test
      extent put back into the production denominator code the old classifier
      had written off as test-only. A baseline that only ever moves in the
      tightening direction is the point of the ratchet, so it is locked in.

### 7. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh`
- [x] `cargo clean`
