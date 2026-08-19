# Persistence schema-freeze requirements

GIWRI's architecture is now specific enough to begin implementing the execution skeleton, definition-history store, and local immutable evidence model. The remaining risk is no longer that the project lacks a coherent architecture; it is that a few durable identity and record-shape requirements could be omitted from the first persisted schema and become expensive to retrofit later.

This document is a **schema-freeze checklist**, not a new subsystem proposal. It distinguishes decisions that are already settled from requirements that must be represented before GIWRI treats its durable record model as stable.

## Already-settled architectural commitments

The following decisions are already recorded elsewhere and should be treated as established design constraints rather than reopened as storage-format questions:

- **Boring execution kernel, rich immutable evidence.** The kernel records authoritative execution facts; higher layers interpret them.
- **Preserve observations; recompute interpretations.** Derived statistics, simulation models, and workflow recommendations are rebuildable analytical state rather than execution truth.
- Workflow definitions have immutable exact revisions plus longitudinal lineage that may branch and merge.
- GIWRI-mediated authoring is the intended edit path because it can capture rename/split/merge/replacement intent when the change is made.
- Raw-text edits remain valid but may create **unbound lineage** until correspondence is reconciled.
- A complete definition with unavailable or unverifiable prior provenance may be reported as **apocryphal** without implying invalidity or unsafe code.
- Every executed graph instance pins and preserves its exact normalized definition, elaborated graph, effective non-secret configuration, and relevant treatment/runtime context.
- Project history follows decentralized-VCS principles: complete replicas may work independently/offline and later merge.
- Definition histories may require semantic merges; immutable execution evidence normally converges by stable-identity set union.
- Longitudinal statistics are recomputed over converged evidence so copied history is not double-counted.
- `GraphInstanceId` is a globally portable time-sortable identity, with UUIDv7 as the intended V1 representation.
- Run identity, run comparability/fingerprint, and executor/environment cohort identity are separate concepts.
- Executor identity is pseudonymous by default and should not require IP addresses, MAC addresses, hardware serials, or other unnecessary identifying machine data.
- Author-facing mnemonics are deterministic versioned renderings of canonical IDs, never a second identity system.
- Definition and execution record envelopes are versioned so historical meaning can outlive the GIWRI release that wrote them.
- **Nothing in authoritative logical history is fully deleted.** Physical payloads and replaceable representations may be reclaimed, but an immutable tombstone must retain enough identity, causal Interment context, scope, and schema/digest information to participate correctly in future merge and resurrection-conflict resolution.
- GIWRI's native history is broader than source control: workflow definitions, project/input states, graph instances, results, failures, lineage, and retained evidence participate in one experimental history. Git may be an origin/interoperability layer but is not required to remain GIWRI's historical authority.

The detailed sources for these commitments are:

- [`technical-spec.md`](technical-spec.md)
- [`control-execution-semantics.md`](control-execution-semantics.md)
- [`workflow-definition-lineage.md`](workflow-definition-lineage.md)
- [`decentralized-project-state.md`](decentralized-project-state.md)
- [`execution-identity-and-environment.md`](execution-identity-and-environment.md)
- [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md)
- [`experimental-version-control.md`](experimental-version-control.md)
- [`roadmap.md`](roadmap.md)

## Requirements to settle before durable schema freeze

### 1. Merge-safe identities below `GraphInstanceId`

The design already requires activations, Wakings, and typed execution observations to survive decentralized copy/merge without double-counting. Their durable identity construction is not yet fixed.

Before schema freeze GIWRI must define enough identity structure to answer:

- which exact activation is this?
- which exact Waking/attempt belongs to that activation?
- which exact observation/event is this?
- how are retry and revenance relationships represented without relying on machine-local row numbers or scheduler order?
- how is a copied observation recognized as the same observation after replication?
- how can divergent continuations of one unfinished graph instance be detected rather than accidentally assigning the same local ordinal to two incompatible facts?

The exact representation may use composite identities, generated UUIDs, content-derived records, continuation/epoch identities, or another mechanism. The requirement is that independently mergeable history cannot depend on one process's insertion sequence as its sole durable identity.

### 2. Wall-clock time, monotonic duration, and clock uncertainty are different facts

GIWRI wants long-term performance analysis across laptops, workstations, clusters, and historical software/runtime versions. Wall-clock timestamps alone are insufficient for accurate duration measurements because clocks may jump, slew, drift, or disagree across machines.

The durable timing model should therefore preserve the distinction:

> **Wall clock is for chronology and cross-system correlation. Monotonic time is for elapsed duration.**

Before schema freeze, execution records need a representation capable of retaining:

- explicit UTC wall-clock timestamps for externally meaningful chronology;
- monotonic elapsed measurements or committed durations for queue/execution/publication intervals;
- enough epoch/source information to avoid comparing unrelated monotonic clocks as though they shared one origin;
- clock/source metadata or uncertainty where useful for cross-machine ordering;
- the existing rule that UUIDv7 ordering is chronological locality, not causal authority.

A later analysis should never have to estimate execution duration by subtracting two potentially adjusted wall clocks when the kernel could have recorded a monotonic duration directly.

### 3. Actor/origin identity is distinct from executor identity

`ExecutorInstanceId` answers which pseudonymous machine/executor produced an observation. It does not answer who or what initiated the experiment, authored the workflow change, or owns the experimental cohort.

That distinction matters for queries such as:

```text
Jim's experiments
runs executed on the shared cluster
agent-authored workflow branches
human-reviewed revisions
nightly automated cohorts
```

A run may be initiated by Jim, authored partly by an agent, and physically executed on a shared cluster. These must not be collapsed into one `host_id` or inferred from mutable labels.

Before schema freeze, GIWRI should reserve a privacy-conscious actor/origin dimension capable of representing, where known:

- human initiator/author identity;
- agent/tool author identity;
- automation/service origin;
- experiment/study/cohort ownership or explicit labels;
- provenance/trust origin independent of execution host.

The exact authentication or organizational identity system is not a V1 requirement. The durable records merely need somewhere correct to put this information without overloading executor identity.

### 4. Decentralized reclamation must preserve irreducible tombstones

GIWRI's evidence merge model is intentionally set-union-like. Reclamation therefore cannot mean deleting logical history from one replica and hoping absence will merge sensibly later.

The architecture already separates reclamation authority from execution authority and now fixes the logical invariant:

> **Physical state may disappear. Authoritative historical identity may not.**

Before schema freeze the record model must distinguish at least:

- **physical local reclamation/eviction** — a replica no longer materializes bytes locally;
- **logical retained history** — the authoritative fact/object remains part of project history;
- **logical Interment/tombstone** — an immutable replicated fact that some identity/lineage/reference was deliberately retired relative to a causal frontier.

A tombstone must retain enough metadata to recognize the interred target and compare later-arriving history against the Interment. At minimum the schema needs room for the target identity/type/scope, Interment identity, causal parent/frontier, and versioned identity information required to recognize related descendants. Exact fields and compaction policy remain open.

A missing local blob must never mean "this historical object never existed." Conversely, re-copying old payload bytes from another replica must not erase the tombstone. If another replica contains concurrent descendants, the surviving tombstone is the evidence required to surface resurrection ambiguity rather than silently reviving or erasing one branch.

The remaining schema question is therefore **how compact a tombstone may become while preserving convergence correctness**, not whether tombstones exist.

### 5. Canonical encoding and digest identity need version/domain agility

Content-addressed state and semantic definition identities will become long-lived external references. Their durable representation must not assume that one serialization or one hash algorithm can never change.

Before schema freeze, content-derived identities should carry or imply enough information to preserve:

- the canonicalization/semantic schema version used to produce the digest;
- the digest algorithm/version;
- domain separation between semantically distinct identity namespaces where appropriate;
- verification of immutable objects on import/merge;
- migration to new physical encodings without silently changing logical identity.

This extends the existing distinction between logical `ContentDigest` and physical `StorageObjectId`: physical representation may evolve, while historical semantic identity remains interpretable.

### 6. Generic project-tree ancestry if GIWRI is Git-independent

GIWRI already reserves immutable content-addressed project/source trees for execution. That is not by itself enough to make the GIWRI project self-sufficient without an external source VCS: anonymous snapshots do not say how arbitrary project states descend, branch, or merge.

If the product promise is that a GIWRI experiment does not require Git in order to remember itself, the durable model must be able to represent generic project-state history in addition to Ritual-specific definition history.

Before schema freeze, GIWRI needs record-level answers for:

- exact immutable project-tree identity;
- parent project state(s);
- concurrent branches produced from one prior project state;
- merge project states with multiple parents;
- the exact project/source state pinned by each graph instance;
- external-origin metadata such as a Git commit without making that external repository authoritative;
- enough history to detect rather than overwrite incompatible concurrent edits;
- checkout/materialization of a chosen historical project state independently of whether Git metadata exists.

The exact file-level merge algorithm and source-control UX are not schema blockers. GIWRI may delegate sophisticated source merge, code review, blame, and other software-VCS porcelain to Git indefinitely. The persistence requirement is narrower: arbitrary project states must have durable ancestry if Git-independent experimental history is meant to be real rather than rhetorical.

This supports the broader framing in [`experimental-version-control.md`](experimental-version-control.md):

> **A GIWRI experiment should not need an external VCS in order to remember itself.**

## Important questions that are *not* yet schema blockers

Several substantial future features remain intentionally open without preventing Milestone 0/1 work:

- exact Ritual TOML/DSL syntax beyond the current canonical model direction;
- exact CLI verbs for authoring, binding, import/export, branch, merge, reconciliation, and generic project-state checkout;
- GUI workflow editing;
- hosted synchronization services and wire protocols;
- partial/lazy clones and remote artifact materialization;
- cryptographic signing, organizational trust roots, and attestations;
- simulator implementation and statistical-analysis APIs;
- Bell Tower delivery adapters and daemon architecture;
- exact mnemonic word dictionaries beyond the requirement that released mappings be versioned/stable;
- sophisticated line-oriented or language-aware source merge algorithms;
- the physical database/storage engine layout.

A globally stable top-level project/repository UUID is also **not assumed to be required yet**. Decentralized VCS systems can establish common history through shared immutable ancestry rather than repository identity. GIWRI should introduce a project-level identity only if concrete requirements—such as scoped trust, policy, or cross-history grafting—show that ancestry and explicit lineage roots are insufficient.

## Readiness criterion

GIWRI is ready to implement the skeleton now.

It is ready to freeze its first durable schema when the six requirements above have concrete record-level answers and conformance fixtures demonstrate that:

1. independent replicas can create new history without identity collision;
2. copied history reconverges idempotently;
3. performance durations survive clock adjustment correctly;
4. actor, executor, and environment dimensions remain distinguishable;
5. local reclamation cannot erase the tombstone metadata required to interpret later distributed history or resurrection conflicts;
6. old versioned identities remain interpretable and verifiable after schema/implementation evolution;
7. arbitrary project/source states can branch and merge in history without relying on machine-local state or an external Git repository for ancestry.

The goal is not to design every future GIWRI feature before writing code. It is to make sure the first bones are shaped so later systems do not have to break them to learn from the dead.
