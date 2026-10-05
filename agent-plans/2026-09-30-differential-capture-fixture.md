# Plan: Differential clean/incremental CAS capture fixture

**Date:** 2026-09-30

**Status:** Implemented and validated

**Scope:** Prove that two different capture histories which end at the same filesystem state converge on the same canonical CAS tree, while incremental history may retain superseded immutable objects.

**Consumes:** `docs/roadmap.md` M3; `docs/storage-and-execution-view-semantics.md` §3; `docs/retention-residency-and-archive-semantics.md` §7.

**Does not implement:** Incremental filesystem scanning, telemetry, object deletion, or a retention-root policy.

## Acceptance

- Capture an initial project into one CAS, change one file and add another, then capture again.
- Capture the same final filesystem state into a fresh CAS.
- Require different initial/final roots, identical final root digests and tree records, and unchanged subtree identity.
- Prove the incremental CAS still holds the superseded leaf while the clean CAS does not.
- Keep the fixture in a dedicated test module and run the existing coverage gate without changing thresholds.

## Implementation and evidence

- Added `incremental_capture_converges_with_a_clean_capture_of_the_same_final_tree` in `crates/giwri-engine/src/capture_walk/tests/differential.rs`.
- Focused command passed: `cargo +stable test -p giwri-engine incremental_capture_converges_with_a_clean_capture_of_the_same_final_tree`.
- `CARGO_INCREMENTAL=0 ./scripts/check.sh` passed, including repository checks, workspace Clippy, all workspace tests/doctests, the unchanged coverage gate, desktop checks/tests, and the Node supply-chain audit.
- Coverage: 99.17% regions, 100.00% functions, 99.93% summary lines, and zero uncovered LCOV lines.
- The first full-gate attempt exposed the existing lock's `brace-expansion@5.0.9` high advisory. The compatible transitive lock resolution was refreshed to `5.0.12`; `pnpm audit --audit-level=high` then reported no known vulnerabilities, and the full gate passed.
