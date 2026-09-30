# Plan: Decompose the `why graph-instance` query

**Date:** 2026-09-30
**Status:** In Progress
**Scope:** Give the operator-facing GraphInstance explanation a purpose-named module containing its answer model, explanation and rendering logic, and focused tests, while keeping shared history admission/loading and other query families in the existing facade.
**Consumes:** The implemented GraphInstance and continuation semantics in `docs/execution-identity-and-environment.md` and the module-layout guidance in `docs/engineering-rules.md`.
**Does not implement:** Changes to query output, history validation, persistence, schemas, CLI syntax, or the semantics of GraphInstance/continuation provenance.

## Implementation checklist

1. **Pin the existing behavior before moving code**
   - [x] Identify the GraphInstance-specific test cases and their shared test support.
   - [x] Move those tests, without changing their assertions, beneath the new GraphInstance query module; the initial 13 passed before production extraction, and the final focused run passes all 14 after also moving the existing external-path spelling case.
2. **Extract the semantic query boundary**
   - [x] Move GraphInstance answer types, explanation/resolution helpers, and rendering helpers to `why_execution_command/graph_instance.rs`.
   - [x] Keep shared `Recorded` construction, command dispatch, activation-provenance projection, and shared diagnostics in the parent facade; expose only the visibility required by current callers.
   - [x] Preserve current serialization shape, text output, errors, and facade function paths.
3. **Validate and record the decomposition**
   - [x] Run focused GraphInstance tests (14 passed) and the complete `giwri-cli` tests.
   - [x] Run repository pre-commit checks, formatting, workspace Clippy, full workspace tests, and `CARGO_INCREMENTAL=0 ./scripts/coverage.sh` without weakening the gate; coverage passed at 99.16% regions, 100% functions, and zero uncovered LCOV lines.
   - [x] Review the diff for move-only behavior; the moved DTOs and query/render functions match the original, apart from the visibility needed for the test module, and all 14 existing focused test names remain present.
   - [ ] Open a PR stacked on the existing resume-fix baseline; then tick this plan complete.
