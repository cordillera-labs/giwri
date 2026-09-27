# Plan: share Capture tree materialization and gate costly CI jobs

**Date:** 2026-09-26
**Status:** In Progress
**Scope:** Give direct-CAS and refusal-safe staged Capture one implementation of boundary observation and canonical tree construction, with compile-time materializer strategies for their different object lifecycles; move fast quality checks into a prerequisite job so failed checks prevent the workspace test, desktop, and coverage jobs from spending runner time.
**Consumes:** `crates/giwri-engine/src/capture_walk.rs`, Capture refusal regressions in `crates/giwri-engine/src/capture.rs`, `scripts/duplication.sh`, `.github/workflows/ci.yml`, and the CI job-split contract in `agent-plans/2026-09-05-ci-docs-only-fast-path-and-job-split.md`.
**Unblocks:** a narrower, truthful duplication register and fail-fast CI without serializing the successful full-gate jobs behind the long quality suite.
**Does not implement:** runtime-mode flags or weakening the no-CAS-on-refusal guarantee; changing which checks are required for merge; incremental crate testing; any change to Capture identity or persisted record bytes.

## Implementation

### 1. Regression contract

- [x] Pin that direct and staged materializers produce the same canonical tree digest/record for one fixture containing nested directories, symlinks, and executable files.
- [x] Pin that staging leaves the store empty before acceptance; retain the existing refusal test proving an unmapped refusal writes no source objects or record.

### 2. Shared Capture sink

- [x] Replace duplicated storing/staging `Sink` implementations with one shared Capture sink over a typed materializer trait (`Preserved` proofs for CAS, manifest indexes for staging); use no runtime mode flag.
- [x] Share boundary visit handling and rely on trait defaults for no-op directory callbacks; remove the stale `Observed` type and the broad clone-accepted markers.
- [x] Re-run Capture-focused engine tests and the duplication judge/ratchet after the final source shape.

### 3. CI fast preflight

- [x] Run repository rules and the duplication witness/ratchet in a `quality-preflight` job before workspace tests, desktop, coverage, and the remaining quality gates.
- [x] Preserve the required `quality` status as a visible failure if preflight fails; ensure docs-only checks and fail-safe classification behavior remain intact.
- [x] Document the dependency topology and update the earlier CI job-split plan where this owner direction supersedes its parallel-start description.

### 4. Validation and handoff

- [x] Run formatting, repository rules, duplication tests/scan, pedantic Clippy, targeted Capture tests, the complete workspace tests, and the repository coverage gate; fix any failures.
- [ ] Review the final diff and push the follow-up so PR CI verifies the workflow topology.
