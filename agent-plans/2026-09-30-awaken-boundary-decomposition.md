# Awaken Boundary Execution and `why boundary` Decomposition

**Status:** Complete

## Intent

Complete the paired decomposition deferred in `DEFERRED.md`: move the engine-side Capture/Publish crossing mechanics out of `awaken_command.rs`, and move the matching `why boundary` answer/projection/rendering family out of `why_execution_command.rs`. Keep CLI dispatch, durable-record ordering, serialized answers, and rendered output unchanged. The Awaken boundary integration scenarios already live in `awaken_command/boundary_tests.rs`; keep them there. Move the focused `why boundary` unit tests beside their new module. Replace the long internal `run_observed` positional seam with a small options struct naming the observation/workspace controls.

This branch is based on `refactor/why-graph-instance` (PR #131), which already extracts the GraphInstance answer family from the same `why_execution_command.rs` facade. The PR will stack on #131.

## Phase 1 — Characterize the settled behavior

- [x] Confirm the pending decomposition and its paired Awaken/Why boundary in `DEFERRED.md`; confirm the settled boundary-summon contract in the current docs and that PR #131 is the relevant base.
- [x] Run existing focused Awaken boundary and `why boundary` tests before moving code; record their baseline counts: 85 unit tests plus one boundary integration test passed with `cargo +stable test -p giwri-cli boundary`.
- [x] Add focused characterization assertions before extraction only where existing tests do not already pin the serialized answer shape or rendered boundary explanation; the existing `why boundary` cases already pin both JSON transition fields and operator-facing rendering, so no new semantic assertions were needed.

## Phase 2 — Extract Awaken boundary execution

- [x] Move `BoundaryCapture`, crossing outcome/failure state, and the Capture/Publish crossing methods into `awaken_command/boundary.rs`; keep generic graph traversal and ActivationDecider orchestration in the facade.
- [x] Preserve boundary failure/disposition recording order, no-Waking boundary behavior, pinned Capture selection, Publish ambiguity handling, and exact event/report output.
- [x] Replace the long `run_observed` positional seam with a narrowly scoped options struct naming observation and workspace controls; preserve callers and lifecycle.
- [x] Run focused Awaken boundary tests; the combined filter also ran all focused `why boundary` cases (87 unit tests plus one integration test passed).
- [x] Run all `giwri-cli` tests: 511 library unit tests, 1 binary unit test, and all 6 integration tests passed.

## Phase 3 — Extract `why boundary`

- [x] Move the `WhyAuthority`/`WhyBoundary` answer types, authority/cause projection, explain path, boundary failure helpers, and renderer into `why_execution_command/boundary.rs`.
- [x] Re-export the existing public facade names without changing CLI dispatch or serialization.
- [x] Move focused `why boundary` tests into `why_execution_command/tests/boundary.rs`, reusing existing parent fixtures; retain coverage for successful Capture/Publish, each recorded failure shape, serialization, and exact text rendering.
- [x] Run the focused `why boundary` tests (included in the 87 passing unit tests from the combined boundary filter).

## Phase 4 — Close the slice and validate

- [x] Update `DEFERRED.md` and `docs/architecture-test-contract-assessment.md` with the completed boundaries, test locations, and evidence; leave unrelated M3 items open.
- [x] Run formatting, repository rules/pre-commit, workspace Clippy, all-features workspace tests with `GIWRI_REQUIRE_SANDBOX=1`, and `CARGO_INCREMENTAL=0 ./scripts/coverage.sh`.
- [x] Confirm 100% function coverage, at least 99% region coverage, and zero uncovered LCOV lines; review the final diff for move-only behavior and test placement.
- [x] Commit, push the feature branch, and open a PR targeting PR #131's branch; do not merge it.

## Validation results

- `cargo +stable fmt --all` — passed.
- `bash scripts/pre-commit.sh --all` — passed (witnesses, repository rules, duplication gate, and formatting).
- `cargo +stable clippy --workspace --all-targets --all-features -- -D warnings` — passed.
- `GIWRI_REQUIRE_SANDBOX=1 cargo +stable test --workspace --all-features` — passed, including integration tests and doctests.
- `CARGO_INCREMENTAL=0 ./scripts/coverage.sh` — passed: 100.00% functions, 99.16% regions, 99.93% lines, and zero uncovered LCOV lines.
- `git diff --check` — passed; final review confirmed the change is a move/re-export/test-placement refactor with no intended behavior change.
