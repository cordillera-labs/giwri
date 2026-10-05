# Plan: M3 timestamps for independent execution observations

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Apply the accepted observation-timing contract to every implemented independently created durable fact that currently lacks an explicit timestamp, without making chronology a causal ordering rule or rewriting legacy record bodies.
**Consumes:** `docs/observation-timing-semantics.md`, `docs/causal-history-and-convergence-semantics.md`, `docs/persistence-schema-freeze-requirements.md`, and M3 in `docs/roadmap.md`; maintainer decision: timestamp every independent fact.
**Does not implement:** Monotonic durations, global event ordering, M4 expansion/mapped observations, analytics, migrations, or timestamp-based replay/authorization.

## Contract and bounded family inventory

Every new independently created observation gets an `ObservationTimestamp` with `ClockQuality::Unknown` where the runtime has no stronger clock-quality source. The timestamp is advisory chronology only. No continuation edge, Activation order, retry choice, or merge winner may be derived from it.

The implemented missing families are `ExecutionContinuation`, `Activation`, `ResolvedInputSet`, `InputConflict`, `ActivationResolution`, `TerminalDisposition`, `ReuseDecision`, and `StdioFragment`. The existing `GraphInstance`, Waking/attempt-result, runtime-resolution, authority-context, Capture, Publish, and history families already carry their applicable timestamp. `ExpansionInstance` and `MappedOccurrence` remain unimplemented M4 families and are not pulled into this slice.

The new canonical member is `observed_at`, encoded with the existing `ObservationTimestamp` representation. New constructors populate it at fact creation. Decoders accept old bodies without the member as legacy facts with unknown time; encoders omit it for those decoded legacy facts so decode/encode preserves the exact old canonical bytes and record-body digest. No timestamp is inferred from UUIDv7.

## Implementation and validation

### 1. Pin the record and legacy compatibility contract

- [x] Test newly created facts, fixed-time construction, clock quality, malformed-present timestamp rejection, and exact legacy-body round trips.
- [x] Audit every current `RecordKind` below and document the already-covered and not-yet-implemented families.

### 2. Persist timestamps on independent execution facts

- [x] Add timestamps/getters and canonical encoding to the eight families and their typed read projections.
- [x] Share the optional timestamp member and Activation-owned envelope encoding without merging family-specific schemas.

### 3. Make chronology inspectable without implying causation

- [x] Render continuation and Activation timestamps in `why graph-instance` and Activation time in `why activation`, preserving causal tree/branch order.
- [x] Update the roadmap to record completed timing coverage and its M4 boundary.

### 4. Validate the complete slice

- [x] Run focused family/recovery tests, then the repository quality and coverage gate without lowering thresholds.
- [x] Complete the workspace and desktop gates without lowering coverage thresholds.

### `RecordKind` audit

All 27 current `RecordKind` values are accounted for. The 8 previously untimed implemented execution families are this slice; the 14 existing timed families already satisfy the observation contract; 5 reserved families have no current record implementation and stay deferred.

| Coverage | Record kinds | Basis |
| --- | --- | --- |
| Added here | `ExecutionContinuation`, `Activation`, `ResolvedInputSet`, `InputConflict`, `ActivationResolution`, `TerminalDisposition`, `StdioFragment`, `ReuseDecision` | New constructors record `observed_at`; typed projections expose it; legacy absence stays absence. |
| Already timed | `Grimoire`, `RitualRevision`, `TetherResolution`, `Bloodline`, `BloodlineAdvance`, `GrimoireDerivation` | Each history-authority body carries its `AuthorityContext`, which includes the observation timestamp and clock quality. |
| Already timed | `GraphInstance`, `RuntimeResolution`, `RuntimeResolutionResult`, `Waking`, `WakingResult`, `Capture`, `PublishAttempt`, `BoundaryFailure` | Their existing persisted authority/observation fields already carry explicit timestamp and clock-quality data. |
| Not implemented; deferred | `ExpansionInstance`, `MappedOccurrence`, `Promotion`, `Interment`, `Resurrection` | `RecordKind`/typed identities are reserved, but there is no current durable record implementation in the workspace. Expansion/mapped families are M4; lifecycle observations remain outside this slice. |

The CLI `why graph-instance` projection presents continuation and Activation timestamps in JSON and human output, and `why activation` presents its Activation observation time in both modes. These surfaces preserve causal tree/branch ordering and label wall-clock values advisory; timestamps never reorder or imply causation. Legacy optional timestamps are omitted from the JSON projection.

Validation passed on 2026-09-30: workspace Clippy; full workspace tests (including 531 CLI and 975 engine tests); doctests; coverage (99.16% regions, 100% functions, 99.93% lines, zero uncovered LCOV lines); frontend checks/build; dependency audit; and the desktop Rust test profile (8/8). No coverage thresholds were lowered.
