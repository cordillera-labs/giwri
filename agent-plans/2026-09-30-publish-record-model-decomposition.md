# Plan: Extract the Publish record model

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Move Publish's canonical record vocabulary and codecs into a purpose-named private submodule while keeping `publish.rs` as the stable entry-point, effect, and persistence facade.
**Consumes:** The settled Publish module decomposition recorded in `DEFERRED.md` and the destination-approach extraction in PR #130.
**Does not implement:** Changes to canonical bytes, persisted schemas, Publish outcomes, filesystem effects, mutation/recovery behavior, public API paths, or the remaining apply/filesystem-walk decomposition.

## Implementation checklist

1. **Pin the existing record behavior**
   - [x] Identify and run the focused Publish record/codec tests before moving code; record the exact command and counts. Baseline: `cargo +stable test -p giwri-engine publish::` — 102 passed, 0 failed; filtered out 839 engine tests.
   - [x] Confirm the public exports and internal call sites that must retain their existing paths. `giwri-engine/src/lib.rs` re-exports the six record types through `publish`; facade construction/persistence and sibling `destination_approach` code use them internally, while `publish/tests.rs` includes direct fixtures and codec assertions. Keep the crate-root export list and test module path unchanged.
2. **Extract the record boundary**
   - [x] Move `PublicationMode`, `Collision`, `Refusal`, `PublishAttemptOutcome`, `DestinationEvidence`, `PublishAttempt`, and their canonical encoding/decoding helpers and closed-vocabulary proofs into `crates/giwri-engine/src/publish/records.rs`.
   - [x] Keep `Refused`, `PublishFailure`, effect entry points, attempt admission/persistence, and filesystem planning/application in `publish.rs`.
   - [x] Re-export moved public types from `publish.rs`; preserve visibility only as needed by the facade and current unit tests. Record fields remain private; the facade and unit-test descendants use narrow `pub(super)` constructors and existing accessors.
   - [x] Keep the existing `publish/tests.rs` suite in place and preserve all assertions and canonical bytes.
3. **Record the completed boundary**
   - [x] Update the Publish decomposition entry in `DEFERRED.md` with the record module location and remaining apply/filesystem work.
4. **Validate, commit, and open the follow-up PR**
   - [x] Run focused Publish tests, formatting, and `git diff --check`: `cargo +stable test -p giwri-engine publish::` — 102 passed, 0 failed; 839 filtered. Formatted only the five touched Rust files with `rustfmt +stable --edition 2024 --config skip_children=true`; `git diff --check` passed.
   - [x] Run repository pre-commit checks: `bash scripts/pre-commit.sh --all` passed.
   - [x] Run workspace pedantic Clippy, all-features workspace tests with `GIWRI_REQUIRE_SANDBOX=1`, and `CARGO_INCREMENTAL=0 ./scripts/coverage.sh`; all passed. Coverage: 100.00% functions, 99.13% regions (99% floor), 99.92% lines, and zero uncovered LCOV lines.
   - [x] Review the diff as a move/re-export refactor; an independent audit found no semantic or public-visibility issues. The codec bodies, canonical member order, vocabulary proofs, and stable crate-root exports are unchanged; internal construction uses narrow module-scoped helpers. `git diff --check` passed.
   - [x] Commit and push `refactor/publish-record-model`; open [PR #133](https://github.com/cordillera-labs/giwri/pull/133) targeting `refactor/publish-destination-approach` (PR #130).
