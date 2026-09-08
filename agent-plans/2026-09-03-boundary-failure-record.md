# Plan: a durable failure record for boundary Activations

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Close the "Durable failure detail for boundary Activations" deferral with a new additive record family, `BoundaryFailure`, recorded by the `awaken` boundary dispatcher beside the `TerminalDisposition` of any Capture/Publish crossing that did not resolve. The record states which crossing it was, the authored source pattern or destination it was aimed at, the typed refusal, the destination paths established before the crossing stopped, and the full authority envelope carrying the Boundary cause. `why boundary` renders those facts after a restart; a history recorded before the family existed keeps its truthful minimal answer.
**Consumes:** `docs/boundary-summon-semantics.md` §6; `agent-plans/2026-09-03-boundary-summon-execution.md` Phase 8; `crates/giwri-engine/src/{input_conflict.rs,record_encoding.rs,publish.rs,capture.rs}`; `crates/giwri-definition/src/authority_envelope.rs`.
**Unblocks:** operator diagnosis of a failed or ambiguous boundary crossing across a restart.
**Does not implement:** any change to recovery or the execution frontier — the terminal still governs it and nothing reads this family to decide anything; any re-encoding of `TerminalDisposition`, `CaptureRecord`, or `PublishAttempt`; a projection of the new body (its full decoder is the only reader).

## Why a new family rather than a wider disposition

Widening `TerminalDisposition` would re-encode an existing family's bytes: every disposition already recorded would become a body of a shape this build does not write, and the closed-body law would make each one unreadable. A new family adds bytes and changes none.

## Implementation checklist

### 1. Red tests first

- [x] `giwri-engine`: `BoundaryFailure` encode/decode round trip, a byte-pinned body, the closed-body refusal of an unclaimed member, a foreign-family `id`, a misshapen `established` entry, the keyword vocabulary in both directions, the two-record admission through the shared sequence, and both error variants.
- [x] `giwri-cli`: the dispatcher records one on a failed Capture, on a refused Publish, and on an ambiguous Publish (keeping exactly the attempt's established paths); `why boundary` renders the full facts after a reopen; and the detail-less histories still render the minimal truthful answer.

### 2. The family

- [x] `RecordKind::BoundaryFailure` and `DigestDomain::BoundaryFailure`, with their keyword tables and the `ContentKind::for_domain` record arm.
- [x] `crates/giwri-engine/src/boundary_failure.rs`: `BoundaryCrossing`, `BoundaryFailure`, `BoundaryFailureError`, and one `record_boundary_terminal` that takes the detail when there is one, through the existing `record_disposition` preserve-then-admit sequence.
- [x] Lift the path-list encoder and reader into `record_encoding` so `PublishAttempt` and `BoundaryFailure` spell a path list once.

### 3. The dispatcher

- [x] `decide_boundary`/`cross_capture`/`cross_publish` return what the crossing reached plus, when it did not resolve, the detail; the dispatcher records the detail beside the terminal in one transaction.

### 4. The answer

- [x] `why boundary` reads the new family and renders its facts — crossing named singularly, location, refusal, established paths, real authority — keeping the minimal answer for a terminal with no detail beside it.

### 5. Reconciliation

- [x] Close the `DEFERRED.md` entry; reconcile `docs/boundary-summon-semantics.md` §6 and the superseded line of `agent-plans/2026-09-03-boundary-summon-execution.md`.

### 6. Validation

- [x] `bash scripts/dylint.sh` and `bash scripts/check.sh` to completion; `cargo clean` in the worktree before reporting.
