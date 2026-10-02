# Plan: Reconcile M3 roadmap status

**Date:** 2026-10-01

**Status:** Complete

**Scope:** Reconcile M3 roadmap statements against delivered safe-only boundary Publish, read-only local Stash inspection, GraphInstance definition/configuration pinning, and identity-compatible history admission/convergence. Retain broader automatic retry policy and authored merge/force as separate future design work, and leave genuinely open analytics/provenance work open.

**Consumes:** `docs/roadmap.md` M3; `docs/boundary-summon-semantics.md` §§5–6; `docs/state-transition-and-dataflow-semantics.md` §§17–18; relevant Publish entries in `DEFERRED.md`.

**Does not implement:** Publish behavior, retry behavior, authored schema changes, disposition changes, or standalone merge/force changes.

## Acceptance

- M3 marks the safe/create-only boundary Publish node complete.
- Deferred text no longer says the built-in node is missing or implies that node delivery depends on unspecified retry semantics.
- Automatic retry policy and authored merge/force modes remain explicit, separate future design items; `publish_ambiguous` remains non-replayed automatically.
- The current Stash inventory inspection is marked complete with its read-only/no-history-mutation boundary; future retention administration remains separate.
- Roadmap marks exact definition/configuration rooting and identity-idempotent record convergence complete with their existing implementation/test evidence, without claiming a transport protocol.
- The remaining broad provenance-surface and future analysis work are not marked complete by this status pass.
- Existing standalone merge/force capabilities and the bare-file limitation remain accurately described.

## Implementation checklist

### 1. Reconcile scope statements

- [x] Inspect the authoritative boundary Publish semantics and current roadmap/deferred wording.
- [x] Correct the M3 roadmap status and distinguish delivered safe-only Publish from future retries and authored merge/force.
- [x] Rewrite the stale M2 deferred entry as future automatic-retry policy, retaining its historical context without treating the node as outstanding.
- [x] Check adjacent authored-mode deferral for consistency and preserve its separate remaining work.
- [x] Mark the already-implemented read-only local Stash inventory inspection complete in M3, without implying that retention administration exists.
- [x] Reconcile M3's exact-definition-rooting and identity-idempotent convergence bullets against their implementation and tests.
- [x] Clarify that the derived-analytics rule is an established invariant while concrete analysis remains future work.

### 2. Validate the documentation-only change

- [x] Review the diff for semantic consistency and stale claims.
- [x] Run repository documentation/rules validation and verify the worktree diff.

## Validation

- `git diff --check` passed.
- `bash scripts/rules-check.sh` passed.
- Reviewed the M3 roadmap and both Publish deferred entries for consistency; the only remaining `built-in Publish node` roadmap claim is the completed item, while retry and authored merge/force remain independently deferred.
- Verified the existing `store stats` implementation and plan: it opens/enumerates only the local object store, performs no writes or record-registry access, and its absent-store test verifies that no engine state is created.
- Verified definition/configuration pinning in `admit_execution_root`, `graph_instance_pins_captured_file_and_tree_values_but_not_identity_digests`, and the `why graph-instance` pinned-content reader.
- Verified identity-idempotent convergence in the `RecordRegistry` contract and the existing three-replica history/LoreStore fixtures; no sync transport capability is claimed.
