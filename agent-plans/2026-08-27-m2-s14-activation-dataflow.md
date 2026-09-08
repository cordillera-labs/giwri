# Plan: M2 S14 — immutable Activation input resolution with a fail-closed conflict witness

**Date:** 2026-08-27
**Status:** Complete
**Scope:** The pre-Waking half of Activation dataflow: the projection coherence
algebra over declared view targets and immutable values, the `ResolvedInputSet`
record body an Activation and each of its retries executes against, and the
atomic `input_conflicted` group (conflict witness plus terminal disposition)
that terminalizes an Activation before any Waking exists.

**Consumes:** `giwri-store` (`ContentStore::resolve_path`, `RecordRegistry`
transactions), `giwri-definition` (`containment`, `EdgeBinding`, `ValueSource`,
`Disposition`, `AccessMode`, `ViewPath`, `CanonicalJson`), `giwri-domain`
(`TreeEntryKind`, `ContentDigest`, `RecordId`, `ActivationId`).

**Unblocks:** S13 reuse planning (records the miss against a `ResolvedInputSet`
and reuses the `TerminalDisposition` body shape), Waking authorization.

**Does not implement:** reuse/substitution planning, revenance, Gather, Waking
lifecycle, the scheduler, record-body decoding (the execution-history read path
arrives with S13), or any change to view assembly.

## Non-goals

- No second scope algebra: containment comes from `giwri-definition`.
- No second tree walk: broad/narrow composition uses `ContentStore::resolve_path`.
- No second JCS encoder: bodies are built from `giwri_definition::CanonicalJson`.
- No merge, union, or synthesized value on coherent overlap.

## Implementation checklist

### 1. Tests first (red)

- [x] Projection algebra: disjoint targets coexist; same target + same value
      agrees; same target + different kind or digest contradicts; two different
      trees at one target contradict rather than union; broad tree + narrow
      value agrees when the tree already holds exactly that value at that
      relative path; contradicts on differing content, differing kind, absence,
      and a non-directory ancestor.
- [x] Routing validity: a binding paired with a value of the wrong source class,
      the wrong slot, or provenance of the wrong record family is refused.
- [x] `resolve_inputs` yields `Coherent` or `Conflicted`, never a partial set.
- [x] Witness determinism: two independent runs over the same inputs produce
      byte-equal witness encodings.
- [x] Retry: the recorded `ResolvedInputSet` is unchanged by newer values.
- [x] `input_conflicted` is not Waking-backed and is never retryable.
- [x] Atomic group: conflict fact + disposition finalize together; an abandoned
      transaction admits neither; reopening after the interruption exposes
      neither; a retried group admits both.
- [x] Two separate Activations may hold different tree digests at one target.

### 2. Identity domains

- [x] Add `ResolvedInputSet`, `InputConflict`, `TerminalDisposition` to
      `DigestDomain` with `as_str`/`derivation_context`, widen `ALL`.

### 3. `projection.rs`

- [x] `ImmutableValue`, `Projection`, `Overlap`, `Disagreement`, `Coherence`,
      `compose`.

### 4. `record_encoding.rs`

- [x] The canonical body frame these three record families share.

### 5. `input_resolution.rs`

- [x] `PredecessorValue`, `RoutedInput`, `ResolvedInput`, `ResolvedInputSet`,
      `Resolution`, `resolve_inputs`, `InputResolutionError`.

### 6. `input_conflict.rs`

- [x] `WitnessedOverlap`, `OverlapWitness`, `InputConflictFact`,
      `TerminalDisposition`, `record_input_conflict`.

### 7. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`,
      `cargo fmt --all --check`, pedantic Clippy with `-D warnings`,
      `cargo test --workspace`, `scripts/coverage.sh`.
