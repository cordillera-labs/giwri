# Plan: Reusable cache mount binding — research and architecture decision

**Date:** 2026-12-08
**Status:** Not Started
**Scope:** Research and design a declared GIWRI cache mount that lets isolated Summons reuse bounded, non-authoritative working data across recurrence visits and separate Ritual invocations, with safe concurrent use. This plan produces an architecture decision and a separately scoped implementation plan; it does not implement the binding.

**Consumes:** [`docs/technical-spec.md`](../docs/technical-spec.md) §3 and §5; [`docs/storage-and-execution-view-semantics.md`](../docs/storage-and-execution-view-semantics.md); [`docs/state-transition-and-dataflow-semantics.md`](../docs/state-transition-and-dataflow-semantics.md); [`docs/waking-host-filesystem-boundary.md`](../docs/waking-host-filesystem-boundary.md); [`docs/execution-identity-and-environment.md`](../docs/execution-identity-and-environment.md); [`docs/waking-resource-ceiling-semantics.md`](../docs/waking-resource-ceiling-semantics.md); [`docs/crash-and-power-loss-durability-contract.md`](../docs/crash-and-power-loss-durability-contract.md); [`FUTURE_SCALING_CONCERNS.md`](../FUTURE_SCALING_CONCERNS.md); GIWRI's current store, exact-reuse, scratch cleanup, and Capture behavior.

**Unblocks:** repeated build and test work in implementation Rituals; reuse of build state across recurrence visits and later invocations; future cache-aware parallel execution without granting Summons shared access to project files or durable history.

**Does not implement:** any Ritual schema or engine change; a generic action scheduler; remote execution; a shared writable project tree; a build-system-specific Cargo integration; cache use as an authoritative input or result; any change to Capture, Publish, exact-reuse, or durable-history semantics.

**Initial research references (starting points, not decisions):** [Bazel remote caching](https://bazel.build/versions/7.3.0/remote/caching?hl=en); [Bazel command-line reference](https://docs.bazel.build/command-line-reference.html); [Bazel cache-hit debugging](https://docs.bazel.build/versions/main/remote-execution-caching-debug.html). Verify the current documentation and version behavior during the research phase.

## Problem statement

The current implementation Ritual test gate assigns `CARGO_TARGET_DIR` inside each Waking's scratch environment. A later visit receives a new scratch directory, so it recompiles the workspace instead of reusing Cargo's previous target tree. The same loss happens across separate invocations. Keeping `target/` in the project Capture or in every immutable result would retain large, changing build trees as ordinary project state and would couple cache growth to workflow history.

GIWRI already has several related but different mechanisms:

- Capture grants an explicit project file scope and records an immutable project tree.
- `read`, `edit`, and `create` bindings construct a private execution view; eligible `edit`/`create` results may be harvested as immutable outputs.
- `scratch` is private, bounded, per-Waking state that is discarded on terminal paths.
- The CAS retains immutable content, and `reclaim` releases eligible engine-held provider realization content.
- Exact reuse may substitute a previously completed Summon result when the complete recorded execution contract matches. It does not retain a tool's mutable incremental working directory.

None of these is a declared, mutable-but-reusable cache interface. A cache mount is the direction selected for investigation. Its physical implementation, visibility, identity, concurrency rules, and persistence policy remain open for research and review.

## Required properties

The design must preserve these properties:

1. **Cache is an optimization.** A miss, eviction, cache corruption, unavailable cache, or disabled cache cannot change the correctness or authority of a Ritual result. Any cache entry used must be validated according to the cache's content and compatibility rules.
2. **Cache is distinct from workflow state.** Cache writes do not become Capture changes, `edit`/`create` outputs, durable execution facts, or a source of authority. Cache cleanup never removes history or retained result artifacts.
3. **Summons do not share a writable tree.** Each Waking gets a private view or overlay. Parallel Wakings and separate invocations must not mutate each other's in-progress filesystem state.
4. **Concurrent publication is safe.** Cache updates use atomic, integrity-checked publication. Independent concurrent writers must not require a project-wide or registry-wide exclusive handle. Conflict and duplicate-writer behavior must be specified.
5. **Retention is bounded and explicit.** Cache data has its own quota and eviction/cleanup policy, separate from durable CAS retention and project Capture. Cleanup must be inspectable and safe while consumers are active.
6. **Authority remains declared.** A Summon can access only the cache namespace and path it was granted. Cache access must not provide an alias into the host filesystem or broaden project Capture.
7. **Reuse scope is deliberate.** The design must distinguish cache reuse across visits in one graph, separate invocations of the same project, multiple workspaces, and separate projects on a machine. Cross-project sharing must never be ambient.
8. **Build work remains reproducible.** Cache compatibility must account for the inputs that matter to the cache consumer, including toolchain/runtime identity, platform, options, and authored source inputs where applicable. Host paths and incidental physical layout should not silently determine semantic reuse.
9. **Crashes are recoverable.** An interrupted Waking cannot leave a partial entry that is mistaken for a complete cache value. Startup/reclaim/prune behavior must handle abandoned overlays and in-progress publication.
10. **Observability is sufficient.** Operators can identify the cache namespace, effective policy, reuse/miss state, quota pressure, and useful cleanup or diagnostic commands without exposing raw sensitive values.

## Research and design checklist

### 1. Establish the GIWRI boundary

- [ ] Confirm the current binding algebra and persistence rules against `technical-spec.md`, `storage-and-execution-view-semantics.md`, and the schema implementation. Record exactly why `scratch`, `edit`, `create`, exact reuse, and provider realization caching do not satisfy this use case.
- [ ] Trace current CAS reachability, reference accounting, provider realization reclamation, `.giwri/` layout, per-Waking scratch lifecycle, and Capture exclusions. Identify which existing primitives can be reused and which must remain separate.
- [ ] Compare this proposal with the engine-private OCI materialized Runtime cache and its documented move toward verified immutable sharing or copy-on-write snapshots. Record which publication, integrity, and snapshot techniques transfer, and why a Runtime realization cache is not already a workflow-writable cache mount.
- [ ] Read the scaling decisions relevant to local/remote execution, storage growth, concurrent invocations, machine-level services, and rebuildable indexes. Record applicable triggers and invariants; do not treat future worker architecture as current capability.
- [ ] Reproduce the current build-gate configuration as evidence: document where `CARGO_TARGET_DIR` is set, whether each test-gate Waking receives a new directory, and measured cold/warm build costs. Do not change the active implementation Ritual or its Summon inputs as part of this research.

### 2. Survey ecosystem designs

- [ ] Study Bazel's output base, local disk cache, action-cache/CAS split, action key inputs, concurrent cache behavior, size/age garbage collection, and cache-hit observability. Distinguish Bazel's persistent working/output tree from its reusable action-result cache.
- [ ] Study Buck2's local/remote action cache, CAS, isolation, and cache key behavior.
- [ ] Study Pants' local and remote caches, process/action fingerprinting, cache retention, and concurrent access model.
- [ ] Study compiler cache tools applicable to Rust (including `sccache`) and compare compiler-invocation caching with retaining Cargo's `target/` incremental state. Determine which solves this immediate problem and which requires GIWRI support.
- [ ] Study Nix store and build-cache semantics where they illuminate immutable outputs, derivation identity, substitution, and garbage collection. Avoid assuming Nix's derivation cache can preserve arbitrary mutable target directories.
- [ ] For each system, capture primary sources, key identity inputs, mutable versus immutable layers, eviction/GC behavior, crash/concurrency guarantees, and limits or known failure modes. Avoid relying on marketing summaries where implementation or protocol details are available.

### 3. Compare candidate GIWRI models

- [ ] Evaluate a **persistent mutable cache directory** mounted from a stable project- or machine-level cache root. Determine how per-Waking write isolation, locking, crashes, quota enforcement, and concurrent invocations would work.
- [ ] Evaluate a **private copy-on-write overlay over an immutable cache snapshot**, with writes committed as immutable CAS objects and a small mutable namespace/index mapping cache keys to current values.
- [ ] Evaluate a **content-addressed action cache** keyed by declared command, environment, platform, inputs, and output contract, separate from arbitrary build-tool working state.
- [ ] Evaluate a **tool-managed local cache** such as `sccache` as an immediate Ritual configuration improvement that does not require a GIWRI cache binding. State what it would and would not solve compared with `CARGO_TARGET_DIR` reuse.
- [ ] Compare the candidates for arbitrary directory-shaped caches, large mutable trees, duplicate concurrent writes, partial results, eviction, portability, remote storage, explainability, and implementation cost. Identify whether GIWRI needs both a cache-mount contract and a cache backend/service, or whether one abstraction can safely serve both.
- [ ] Decide whether cache namespaces are project-scoped by default, explicitly shareable across compatible projects, or both. Define the identity and authorization boundary for every supported scope.

### 4. Specify the proposed binding contract

- [ ] Define the authored surface: how a Ritual names a cache, target path, namespace, access mode, compatibility class, resource quota, and any persistence policy. Identify whether project configuration supplies defaults or whether the Ritual declaration is authoritative.
- [ ] Define the Waking lifecycle: cache resolution, private view creation, read/write behavior, successful and failed terminal outcomes, atomic publish, cleanup, and abandoned-overlay recovery.
- [ ] Define concurrency semantics for simultaneous reads, simultaneous writes to the same key, independent writes, eviction while mounted, and multiple concurrent invocations. Avoid a single global lock that serializes unrelated project work.
- [ ] Define what is immutable and what is mutable: blob contents, key-to-digest mapping, tree snapshots, index state, and materialized mount. Specify integrity verification and atomic visibility boundaries.
- [ ] Define cache key construction and compatibility checks. Separate the user's namespace/key from a content digest and from any recorded execution identity. State which environment/platform/toolchain differences invalidate entries.
- [ ] Define cache trust and poisoning resistance. A cache must not silently cause unvalidated executable or result data to be accepted across principals or projects; state whether entries are trusted, verified, namespaced, or re-executed.
- [ ] Define failure semantics: cache unavailable, unreadable, corrupt, full, quota exceeded, partial publication, permission refusal, host crash, process crash, and stale index. State which cases fall back to a miss and which refuse execution.
- [ ] Define cleanup commands and status reporting. Separate pruning from durable `giwri reclaim`; define size/age limits, active-use protection, and what is reported when an eviction policy cannot meet its quota.
- [ ] Define provenance: what the Waking records about cache identity and policy, and whether hit/miss/entry identities are durable facts, diagnostics, or only local telemetry. Keep cache content out of the authoritative result graph unless an explicit semantic dependency requires it.

### 5. Review risks and settle decisions

- [ ] Request independent reviews from storage/CAS, execution isolation, workflow authoring, concurrency/scaling, and developer-tooling perspectives. Ask reviewers to challenge the model with parallel feature builds, repeated visits, cache eviction during use, poisoned/stale entries, process interruption, and switching between different source trees.
- [ ] Resolve every blocking review finding in the plan. Record the rejected alternatives and the concrete reason for rejecting them; preserve disagreements that remain open rather than flattening them into consensus.
- [ ] Validate that the proposal does not violate the core state law: immutable state is shared, mutable execution state is private, and external authority is explicit.
- [ ] Produce a decision table covering: cache identity/scope, mount model, write commit boundary, cross-invocation behavior, concurrent writer behavior, security boundary, eviction, crash recovery, provenance, and first supported use case.
- [ ] Write the resulting architecture decision and a separate bounded implementation plan with schema/version impacts, test-first coverage, migration/compatibility behavior, and required validation. Keep implementation explicitly unauthorized until the owner approves that plan.

## Evidence and completion criteria

This plan is complete when:

- ecosystem comparisons cite primary sources and clearly distinguish persistent build working state from action-result caches;
- the repository's existing Capture, CAS, execution-view, exact-reuse, scratch, and reclamation invariants are accurately stated;
- at least two viable cache models have been compared against parallel and cross-invocation requirements;
- cache namespace identity, concurrency, integrity, eviction, crash, security, and provenance questions have explicit answers or named unresolved decisions;
- reviewers' findings and dispositions are recorded;
- an architecture decision and a separately scoped implementation plan are ready for owner review;
- no implementation changes have been made under this plan.
