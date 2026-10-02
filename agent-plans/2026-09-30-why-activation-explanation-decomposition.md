# Plan: Decompose the `why activation` explanation

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Give the operator-facing Activation explanation a purpose-named module containing its answer DTOs, recorded-fact projection and rendering logic, and focused tests, while keeping whole-history admission/loading and CLI dispatch in the existing facade.
**Does not implement:** Changes to serialized shape, text output, errors, history reads, CLI syntax/dispatch, or Activation/provenance semantics; extraction of GraphInstance, boundary, or other `why` families.

## Implementation checklist

1. **Pin existing activation behavior before extraction**
   - [x] Identify the Activation-specific tests and shared fixtures; baseline the focused test set before moving it (7 projection/provenance tests plus the mixed input-conflict test passed).
   - [x] Relocate the focused Activation explanation/provenance tests unchanged into `why_execution_command/tests/activation.rs`; keep the mixed input-conflict rendering test with its parent-family tests. Baseline and post-move focused tests pass (7 tests); the broader activation baseline matched 28 tests.
2. **Extract the Activation answer boundary**
   - [x] Move `WhyAttempt`, `WhyResolution`, `WhyReuse`, `WhyActivation`, `WhyActivationProvenance`, `WhyActivationEdge`, and `WhyConflictSummary` to `why_execution_command/activation.rs`.
   - [x] Move conflict/provenance projection, explanation, reuse, corruption-diagnostic, and Activation rendering helpers into the new module.
   - [x] Re-export existing facade DTO/function names; preserve `Recorded` construction, whole-history reads, caller paths, serialization, rendering, and errors. `activation_provenance` and `corrupt_provenance` remain parent-visible for shared GraphInstance explanation.
3. **Validate this bounded slice**
   - [x] Run formatting, the focused Activation tests, strict Clippy for `giwri-cli` targets, and `git diff --check`; review that the production move is behavior-preserving. Formatting and diff checks passed; Activation 7/7, GraphInstance 12/12, mixed input-conflict 1/1, and strict all-target/all-feature Clippy passed.
   - [x] Run workspace Clippy, all-features workspace tests, and the official coverage gate.
4. **Publish the validated slice**
   - [x] Commit the bounded extraction and open [PR #134](https://github.com/cordillera-labs/giwri/pull/134) against the resume-attribution prerequisite branch.

## Validation results

- Focused Activation tests: 7 passed; GraphInstance shared-provenance tests: 12 passed; mixed input-conflict test: 1 passed.
- `cargo +stable fmt -p giwri-cli -- --check`, strict CLI Clippy, workspace Clippy, workspace all-features tests/doctests, repository rules, and duplication gate passed.
- `./scripts/coverage.sh` passed: 99.16% regions, 100.00% functions, 99.93% summary line coverage, and zero uncovered LCOV lines.
- `./scripts/check.sh` reached and passed coverage, then returned nonzero in the unrelated desktop dependency audit: 3 existing `brace-expansion` advisories (1 moderate, 2 high). Desktop typecheck, formatting, and build succeeded; this slice changes no desktop or package-lock files.

## Refresh after the stacked base merged

- Reapplied the extraction onto `fix/resume-attribution-not-authorization` after PRs #131 and #132 merged. Kept the newer GraphInstance and boundary modules, and moved the activation-specific provenance tests rather than duplicating them.
- Refreshed tree validation: all 515 `giwri-cli` tests passed, strict all-target/all-feature CLI Clippy passed, formatting and diff checks passed, and `./scripts/coverage.sh` passed at 99.16% regions, 100.00% functions, 99.93% summary lines, with zero uncovered LCOV lines.
