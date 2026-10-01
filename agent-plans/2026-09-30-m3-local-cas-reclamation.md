# Plan: Local CAS unreachable-object reclamation

**Date:** 2026-09-30
**Status:** Complete
**Scope:** Add engine-only, local-only typed root discovery and an explicit `giwri reclaim objects plan|apply` path that collects CAS objects unreachable from every admitted historical record, while preserving all registered history and failing closed whenever the root graph cannot be established completely.
**Consumes:** M3 reclamation in `docs/roadmap.md`; the user's decisions for local-only typed references and a hash-based local index; existing complete local-object and record-registry enumeration; `PhysicalObjectStore::remove`; the existing explicit plan/apply pattern for runtime-cache reclamation.
**Does not implement:** Release/Cremation or retention-claim policy; deleting registry admissions or any registered record body; Interment or active-lineage selection; remote/backend-generic collection; JSON-shaped reference guessing; a persisted reference index; automatic or workflow-authorized reclamation.

## Product and architecture contract

- Every admitted record remains a root, regardless of current lineage selection or age. Reclamation may remove only local CAS objects that no complete, validated typed traversal from those roots reaches.
- Start from every complete `RecordRegistry::enumerate(None)` admission, root each record-body digest, validate its body identity and digest domain against the admission, and extract only explicitly typed references to retained CAS content. Recursively traverse `Tree` children through the existing canonical `ContentStore::load_tree` decoder.
- Use a per-operation in-memory hash index/set for object identities and visited content digests. This is not persisted authority or a second index to maintain; each run rebuilds it from the complete local inventory and admitted history.
- Never use `ContentIndex` as reachability authority. Keep its rebuildable descriptors consistent when objects are removed; if cleanup is ordered before removal, an interruption leaves a repairable index-behind state rather than an index claiming an absent object.
- A missing referenced object, corrupt/malformed object, incomplete enumeration, record/admission mismatch, or unsupported record family makes the complete plan fail before its first deletion. The administrative API accepts the concrete `LocalObjectStore`; it does not widen this slice into a backend-generic removal capability contract.
- The five currently undecoded families (`ExpansionInstance`, `MappedOccurrence`, `Promotion`, `Interment`, `Resurrection`) refuse CAS collection when admitted. Adding a decoder later must also add its typed reference visitor before collection can proceed.
- `plan` is advisory and read-only. `apply` recomputes roots and candidates under the project's exclusive durable registry handle; it never consumes a stored or previously printed plan. A store with no object layout reports an empty plan without creating engine state.
- Apply reports logical object counts and retained payload sizes, not filesystem allocation or guaranteed disk blocks freed. Per-object removal may be partially complete on an I/O failure; the report/error must not claim all-or-nothing success.

## Implementation checklist

### 1. Add root-safety tests first

- [x] Verify every registered record body is retained regardless of lineage selection.
- [x] Verify typed references from Capture/Publish, GraphInstance, RitualRevision, resolved inputs, input conflicts, Waking results (including harvested and stream content), activation resolutions, stdio fragments, and every other currently decoded family keep referenced objects.
- [x] Verify a referenced Tree recursively keeps nested Tree and leaf objects; duplicate/shared references are visited once; an unreferenced object is a candidate.
- [x] Verify unsupported record families, malformed bodies, wrong body identity/domain, missing referenced objects, corrupt Tree values, and incomplete inventories prevent deletion.
- [x] Verify index maintenance precedes deletion, `plan` does not create absent state, `apply` recomputes rather than trusting prior output, and removal failures accurately report the completed prefix.
- [x] Verify malformed/symlinked local object layouts fail closed and leave any outside target untouched, including through the actual CLI process.

### 2. Add exhaustive typed record-reference extraction

- [x] Add a closed `RecordKind` dispatch using owning-family decoders; explicitly refuse currently undecoded families rather than skipping them.
- [x] Expose complete validated content-reference projections where existing projections omit admitted members, including harvested `WakingResult` values and `ActivationResolution` slot values.
- [x] Separate stored CAS references from identity-only `ContentDigest` values so identity digests are never treated as object roots.
- [x] Validate each decoded body against the `RegisteredRecord` identity and owning family's digest domain before accepting its references.

### 3. Implement the local typed root planner

- [x] Build a hash-based physical-identity/content map from complete `LocalObjectStore` enumeration, refusing identities that do not map through trusted deterministic placement.
- [x] Root all registered record bodies and typed retained-content references; traverse Merkle trees with a hash-based visited set through `ContentStore::load_tree`.
- [x] Return candidates only after full inventory and typed roots are verified. Do not consult JSON scans or the rebuildable content index to infer references.
- [x] Keep planning read-only; use an exclusive mutable registry borrow for apply, with the CLI retaining the shared durable metadata handle through deletion.

### 4. Expose explicit local `plan|apply`

- [x] Add `giwri reclaim objects plan|apply` using the established project anchor and exclusive registry-handle pattern.
- [x] Keep `plan` non-creating for absent state and have `apply` recompute under registry authority through object/index removal.
- [x] Preflight the complete concrete local candidate set; discard rebuildable content-index entries before object removal so interruption leaves recoverable metadata.
- [x] Render a stable machine payload and human summary. Byte measures mean retained payload lengths, not allocated space or physical I/O.

### 5. Document and validate

- [x] Update CLI/API docs, storage semantics, roadmap, and this plan for local-only typed roots, fail-closed unsupported records, concurrency boundaries, and non-goals.
- [x] Run focused tests, formatting, architecture/repository rules, Clippy, complete workspace tests, desktop checks, and the strict coverage gate (100% functions, at least 99% regions, zero uncovered LCOV lines); no thresholds were lowered.
- [x] Build and smoke-test the actual CLI binary against isolated projects with live, orphaned, empty, and malformed/symlinked CAS layouts.
- [x] Review for history deletion, persisted reference authority, JSON scanning, unsafe partial claims, and project-root/path escape.
- [ ] Commit, push, and open the stacked PR after the branch passes the required gates.

**Validation:** `bash ./scripts/check.sh` passed on 2026-09-30, including all workspace tests, 100% function coverage, 99.93% region coverage, zero uncovered LCOV lines, and the separate desktop check. The CLI integration tests exercised the compiled `giwri` process. The only check-script notice was that this isolated worktree does not have `.githooks` configured; its pre-commit witnesses were run directly by the gate.
