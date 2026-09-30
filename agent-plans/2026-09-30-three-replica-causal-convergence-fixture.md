# Plan: Add the three-replica causal convergence fixture

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Complete the open M3/A3 convergence evidence with a deterministic three-replica history fixture that checks identity-preserving union across every merge ordering and grouping, then exercise the same copied and concurrent observations through the LoreStore admission/reopen path.
**Consumes:** `docs/causal-history-and-convergence-semantics.md` §§2–5, 12.1–12.3; `docs/decentralized-project-state.md`'s identity-compatible execution-history union; assessment item 24.
**Does not implement:** A network synchronization protocol, a new merge API, changing projection semantics, or using timestamp/UUID order as causality.

## Implementation checklist

1. **Pin the whole-model algebra in tests first**
   - [x] Construct three deterministic replica closures with the same copied base, independent concurrent advances, explicit causal descendants, and rival Scion claims.
   - [x] Assert all six replica permutations under both binary groupings converge to one closure; repeated copied observations are admitted once; the rival/concurrency and deterministic projection remain intact.
   - [x] Perturb observation timestamps, identity ordering, and record ingestion order while checking that only identities/body evidence change, never the explicit causal relationships or rival outcome.
   - [x] Add a same-identity/different-body negative that fails as `DivergentRecordBody`, not a fourth concurrent fact; `cargo +stable test -p giwri-history three_replica_history_union_converges_without_inventing_causality` passes.
2. **Exercise the durable LoreStore assembly seam**
   - [x] Create three isolated LoreStore replicas from one copied base, advance each independently through two causal revisions, then admit their copied/concurrent records into one destination in varied order and more than once. Before record admission, the fixture copies each revision's referenced `DefinitionText` by its existing logical digest; `LoreStore::admit` is intentionally record admission, not a transport protocol.
   - [x] Reopen and verify the joined store; assert one copy of each identity, all independent branches, and rival claims survive.
   - [x] `cargo +stable test -p giwri-lore three_copied_lore_replicas_admit_concurrent_descendants_and_reopen` passes.
3. **Close the evidence gap and validate**
   - [x] Update `DEFERRED.md` and assessment §5.14/item 24 with the new evidence; replace the stale `legacy_import.rs` reference with the current LoreStore record-admission evidence.
   - [x] Run formatting, repository pre-commit checks, focused and full history/lore tests, workspace Clippy, all-features workspace tests, and the unchanged workspace coverage gate.
   - [x] Review the fixture against the causal invariants, mark this plan complete, and open [PR #135](https://github.com/cordillera-labs/giwri/pull/135) stacked on the existing resume-fix baseline.

## Validation results

- Focused fixture tests passed: `three_replica_history_union_converges_without_inventing_causality` and `three_copied_lore_replicas_admit_concurrent_descendants_and_reopen`.
- Full `giwri-history` and `giwri-lore` suites passed (97 and 51 tests); `GIWRI_REQUIRE_SANDBOX=1 cargo +stable test --workspace --all-features` passed.
- Workspace Clippy with warnings denied and `bash scripts/pre-commit.sh --all` passed on the final helper structure.
- `CARGO_INCREMENTAL=0 ./scripts/coverage.sh` passed: 99.17% regions, 100.00% functions, 99.93% summary line coverage, and zero uncovered LCOV lines.
