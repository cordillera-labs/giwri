# Plan: Decompose Waking tests by behavioral responsibility

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Move the large inline Waking unit-test suite into purpose-named library test modules while preserving the fixtures, test cases, and their coverage-gate participation.
**Consumes:** `crates/giwri-engine/src/waking.rs`; `docs/engineering-rules.md`'s rule that test navigation should follow conceptual responsibility; `scripts/coverage.sh`; the resume-attribution prerequisite branch, whose fixes restore the repository rules gate on the current `main` baseline.
**Does not implement:** Production-code extraction, execution or record behavior changes, altered assertions, integration-test relocation, or changes to coverage thresholds.

## Implementation checklist

1. **Pin the existing evidence before moving it**
   - [x] Record the current Waking test names and run the complete `giwri-engine` library test suite as the baseline (72 names captured; full suite passed 941/941 using the shared target).
   - [x] Keep reusable fixtures/helpers in the parent test module; identify behavior-based groups: `lifecycle`, `runtime_secrets`, `scheduler_and_graph`, `stream_evidence`, and `exact_reuse`.
2. **Separate tests by responsibility without changing them**
   - [x] Convert the inline `waking.rs` test module into the adjacent `waking/tests.rs` unit-test module.
   - [x] Move existing test cases and any narrowly shared helpers into purpose-named child modules: `lifecycle`, `runtime_secrets`, `scheduler_and_graph`, `stream_evidence`, and `exact_reuse`.
   - [x] Preserve each test's name, body, assertion, fixture semantics, and library-unit-test status; do not edit production code. The exact 72-name inventory and focused library run confirm the cases remain present and executable; `waking.rs` changes only at the test-module boundary.
3. **Verify the decomposition is behavior-neutral**
   - [x] Compare the pre- and post-move test-name inventories for exact one-to-one preservation; run the focused Waking tests and formatting checks. The sorted inventories are identical (72 names); all 72 focused unit tests pass; formatting check passes.
   - [x] Review module names and boundaries for cohesive responsibilities rather than arbitrary file-size reduction; confirm no production diff. Shared fixtures remain in the test parent, group-specific helpers travel with their tests, and production code is unchanged.
4. **Run the repository validation gates**
   - [x] Run repository rules/pre-commit checks, strict workspace Clippy, all-features workspace tests, and `CARGO_INCREMENTAL=0 ./scripts/coverage.sh` without changing thresholds; fix any failures and record exact results. `bash scripts/pre-commit.sh --all` and `cargo +stable clippy --workspace --all-targets --all-features -- -D warnings` passed; `cargo +stable test --workspace --all-features` passed; coverage passed at 99.15% regions, 100.00% functions, 99.93% summary lines, and zero uncovered LCOV lines.
5. **Publish the validated slice**
   - [x] Commit the test-only decomposition, push its branch, and open [PR #136](https://github.com/cordillera-labs/giwri/pull/136) against `fix/resume-attribution-not-authorization`.
