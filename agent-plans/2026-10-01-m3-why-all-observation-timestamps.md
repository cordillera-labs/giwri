# Plan: Expose timestamps for every fact in recorded why reports

**Date:** 2026-10-01
**Status:** Complete
**Scope:** Complete the existing recorded `why` projections so each independently timestamped observation they explain exposes its recorded UTC-millisecond time and clock quality, while preserving causal/branch/attempt order and omitting chronology only where legacy records genuinely have no timestamp.
**Consumes:** `docs/observation-timing-semantics.md`, `docs/causal-history-and-convergence-semantics.md`, and the maintainer decision to timestamp every independent durable fact.
**Does not implement:** New persisted record fields, new `why` targets, timestamp-based sorting or inference, lifecycle/history analytics, schema migration, or changes to causal relationships.

## Contract and surface inventory

Timestamps are advisory chronology, never a causal edge or a tie-breaker. This slice changes only the JSON and human-readable inspection projections. It exposes timestamps already persisted on Waking authorization/result, RuntimeResolution authorization/result, Capture/Publish/BoundaryFailure authority, admission Capture, and Waking attempt rows nested under Activation. Records without a timestamp due to legacy optional fields remain absent; required persisted timestamps remain present. No UUID time is inferred.

| Recorded `why` surface | Fact timestamps to expose |
| --- | --- |
| `why waking` | Waking authorization, WakingResult, nested RuntimeResolution authorization/result; retain existing input-set and stdio-fragment timestamps |
| `why activation` | Each projected Waking authorization and its optional WakingResult; retain Activation, terminal, resolution, reuse, and conflict timestamps |
| `why runtime-resolution` | RuntimeResolution authorization and its optional RuntimeResolutionResult |
| `why boundary` | CaptureRecord, PublishAttempt, or BoundaryFailure authority time; retain terminal-disposition time |
| `why graph-instance` | Admission CaptureRecord authority time; retain GraphInstance, continuation, and Activation times |
| `why input-conflict` | Already complete; regression-check only |

## Implementation and validation

### 1. Pin the projection contract with tests first

- [x] Add focused JSON and human-rendering tests for each listed observation timestamp, including known fixed times and clock qualities.
- [x] Verify absent result records omit result timestamps, and legacy optional observation times remain omitted rather than fabricated.
- [x] Verify human chronology labels say advisory/not causal and existing causal, branch, and attempt ordering is unchanged.

### 2. Project persisted timestamps without changing authority

- [x] Extend `WakingResultEvidence` with the required timestamp already present in its validated body.
- [x] Carry Waking, WakingResult, RuntimeResolution, RuntimeResolutionResult, AuthorityContext, and admission Capture times into their typed `why` report fields.
- [x] Keep field names contextual where a report contains multiple fact times; never derive an ordering or timestamp from identity.

### 3. Render chronology and update M3 documentation

- [x] Render every new timestamp in the corresponding human report, labeling it advisory and not causal.
- [x] Update the M3 roadmap to mark all currently implemented observation timestamps inspectable through their applicable recorded `why` projections, without claiming future lifecycle records exist.

### 4. Validate the completed slice

- [x] Run focused CLI/engine projection tests, architecture checks, formatting, pedantic Clippy with warnings denied, the full workspace/desktop suite, and the coverage gate via `bash scripts/check.sh`; fix failures without lowering thresholds.

## Safety invariants

- Stored canonical bodies and record identities are byte-for-byte untouched by this report-only slice.
- Timestamps do not reorder any fact list or create a causal relation.
- Unrecorded terminal outcomes, absent attempt results, and legacy optional timestamps stay absent.
- Existing secret redaction and exact recorded-evidence validation remain unchanged.
