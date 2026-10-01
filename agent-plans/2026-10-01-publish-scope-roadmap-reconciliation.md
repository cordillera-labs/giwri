# Plan: Reconcile boundary Publish roadmap status

**Date:** 2026-10-01

**Status:** Complete

**Scope:** Correct M3 roadmap and deferred-work wording so it reflects the implemented safe-only boundary Publish node and read-only local Stash inspection, while retaining automatic retry policy and authored merge/force as separate future design work.

**Consumes:** `docs/roadmap.md` M3; `docs/boundary-summon-semantics.md` §§5–6; `docs/state-transition-and-dataflow-semantics.md` §§17–18; relevant Publish entries in `DEFERRED.md`.

**Does not implement:** Publish behavior, retry behavior, authored schema changes, disposition changes, or standalone merge/force changes.

## Acceptance

- M3 marks the safe/create-only boundary Publish node complete.
- Deferred text no longer says the built-in node is missing or implies that node delivery depends on unspecified retry semantics.
- Automatic retry policy and authored merge/force modes remain explicit, separate future design items; `publish_ambiguous` remains non-replayed automatically.
- The current Stash inventory inspection is marked complete with its read-only/no-history-mutation boundary; future retention administration remains separate.
- Existing standalone merge/force capabilities and the bare-file limitation remain accurately described.

## Implementation checklist

### 1. Reconcile scope statements

- [x] Inspect the authoritative boundary Publish semantics and current roadmap/deferred wording.
- [x] Correct the M3 roadmap status and distinguish delivered safe-only Publish from future retries and authored merge/force.
- [x] Rewrite the stale M2 deferred entry as future automatic-retry policy, retaining its historical context without treating the node as outstanding.
- [x] Check adjacent authored-mode deferral for consistency and preserve its separate remaining work.
- [x] Mark the already-implemented read-only local Stash inventory inspection complete in M3, without implying that retention administration exists.

### 2. Validate the documentation-only change

- [x] Review the diff for semantic consistency and stale claims.
- [x] Run repository documentation/rules validation and verify the worktree diff.

## Validation

- `git diff --check` passed.
- `bash scripts/rules-check.sh` passed.
- Reviewed the M3 roadmap and both Publish deferred entries for consistency; the only remaining `built-in Publish node` roadmap claim is the completed item, while retry and authored merge/force remain independently deferred.
- Verified the existing `store stats` implementation and plan: it opens/enumerates only the local object store, performs no writes or record-registry access, and its absent-store test verifies that no engine state is created.
