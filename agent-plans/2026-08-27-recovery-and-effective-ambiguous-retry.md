# Plan: Recovery and effective `ambiguous_retry` (M2 slice S15)

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Reconstruct the execution frontier of a reopened project from recorded
facts alone, classify each Activation into the inferred-state table
`control-execution-semantics.md` freezes, govern replay of an ambiguous Waking by
the `ambiguous_retry` value **recorded on that Waking**, and fail closed on every
invalid recovered state rather than reinterpreting history.

**Consumes:** `giwri_store::{verify, RecoveryState, Promised, IntegrityFailureKind}`;
the S13/S14 execution record families in `giwri-engine`.

**Unblocks:** resume, retry policy, operator reconciliation.

**Does not implement:** an operator reconciliation CLI, cross-replica
reconciliation, retry budgets, revenance.

## 1. Tests first (red)

- [x] the six inferred-state rows, one test each, driven from persisted state
- [x] AR-01..AR-06 against real Waking records
- [x] one fail-closed test per invalid recovered state
- [x] frontier reconstruction after interruption at each execution failpoint
- [x] `input_conflicted` survives resume without becoming retryable
- [x] two resumes of one frontier yield distinct sibling continuations
- [x] the recorded policy is honored after the definition changes

## 2. Record decoders, beside their encoders

- [x] `CanonicalJson::text`/`integral` read accessors on the one JCS encoder
- [x] public keyword inverses: `Disposition::from_key`, `AmbiguousRetry`,
      `BindingKind`, `NetworkAuthority`, `ReuseOutcome`
- [x] `record_encoding`: `RecordDecodeError` and the shared `BodyReader`
- [x] `Waking::decode`, `TerminalDisposition::decode` — full round trips
- [x] `WakingResultFacts`, `ActivationResolutionFacts`, `InputConflictFacts`

## 3. The ambiguous-Waking policy

- [x] `ambiguous`: `AmbiguousWaking`, `ReplayDecision`, `ReplayPermission`

## 4. Frontier reconstruction

- [x] `instance_recovery`: `FrontierState`, `ActivationFrontier`,
      `ExecutionFrontier`, `RecoveryFailure`, `reconstruct`, `resume`

## 5. Deferred work and validation

- [x] `DEFERRED.md`: the operator reconciliation surface
- [x] architecture checks, fmt, clippy, workspace tests, coverage gate
