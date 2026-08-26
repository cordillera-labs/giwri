# Persistence schema-freeze requirements

GIWRI's architecture is now specific enough to begin implementing the execution skeleton, definition-history store, logical CAS, immutable dataflow model, mutable/immutable filesystem boundary, project-state ancestry/selection model, and local lifecycle/storage administration. The remaining risk is no longer architectural incoherence; it is omitting durable record shapes or abstraction boundaries that would later be expensive to retrofit.

This document is a **schema-freeze checklist**, not a new subsystem proposal.

## Already-settled architectural commitments

The following are established constraints rather than storage-format questions:

- **Boring execution kernel, rich immutable evidence.**
- **Preserve observations; recompute interpretations.**
- workflow definitions have immutable exact revisions plus longitudinal lineage that may branch/merge;
- execution pins exact normalized definition/configuration rather than following mutable source;
- project evidence follows decentralized-VCS principles and copied observations reconverge by stable identity;
- GraphInstance continuation ancestry is explicit: root continuation, child continuation on resume, sibling continuations on divergent resume;
- independently created durable historical observations/events use opaque UUIDv7 identities at every level; child identities are independently generated rather than derived from parent IDs;
- canonical immutable semantic values use deterministic versioned content-derived identities; equal canonical content intentionally converges while different canonical values sharing one digest are an integrity failure;
- **content identity establishes equality/correspondence, never historical provenance by itself; provenance requires an authoritative provenance fact;**
- causal, structural, lineage, fan-out, and retry relationships are represented explicitly rather than encoded into observation IDs;
- content digests are BLAKE3 under per-identity-class domain separation; structured canonical values encode as RFC 8785 canonical JSON, raw byte payloads and exact authored definition text digest as raw bytes, and directory state uses versioned Merkle tree records;
- terminal disposition uses the closed top-level vocabulary `resolved` / `execution_failed` / `contract_failed` / `input_conflicted` / `abandoned` / `skipped` with a registered typed detail layer; `pending` is the absence of a disposition record and intermediate Waking lifecycle is inferred from ordinary Waking/`WakingResult` facts rather than a separate transition log;
- gather reuse envelopes are projection-defined, with a minimal default projection of resolved member values plus declared mapped keys;
- gather persists a semantic `GatherPopulation` canonical value and a UUIDv7-identified provenance manifest as one authoritative manifest→population association; the manifest references the population, and the population is byte-for-byte reproducible from the manifest plus the authoritative record closure it references;
- **immutable state is shared; mutable execution state is private; shared mutable state is an explicit effect;**
- `ContentDigest` semantic identity is separate from `StorageObjectId` physical representation;
- logical CAS, physical object storage, authoritative history storage, and process materialization are separate roles;
- directory binding scope recurses by definition; `edit`, `create`, and `scratch` have distinct origin/lifecycle semantics;
- **data flows through the graph by immutable value reference, never by mutable pathname or “latest result”;**
- before reuse planning/execution, every causally reached Activation either obtains a reconstructable immutable resolved input set or terminalizes with a reconstructable pre-Waking input-conflict fact;
- overlapping immutable input projections compose only when they describe one coherent execution view; coherent overlap performs no merge and contradictory overlap yields `input_conflicted`;
- retries preserve the resolved input set; revenant Activations resolve inputs anew; an input-conflicted Activation has no Waking to retry;
- `WakingResult`, `ActivationResolution`, and pre-Waking input-conflict facts are separate semantic roles;
- a Waking becomes authoritative immediately before user code may be spawned; no separate durable launch-authorization event is required;
- a recorded Waking without a `WakingResult` is potentially executed and must never be treated as definitely never-started;
- `WakingResult` is the terminal physical-attempt fact and absorbs process outcome, validation, classification, retained evidence, and harvested output references needed for ordinary recovery;
- referenced immutable content becomes durable before authoritative records are allowed to reference it; unreachable objects left by interrupted insertion do not imply recorded semantic results;
- when one terminal Waking determines the final semantic fate of the Activation, the `WakingResult` and corresponding `ActivationResolution` or terminal disposition record atomically in one local authority transaction; retryable results may leave the Activation unresolved;
- a pre-Waking input conflict instead records its conflict fact and `input_conflicted` terminal disposition atomically without creating a `WakingResult`;
- crash consistency is local ordering, while independently resumed sibling continuations are preserved and reconciled later rather than prevented with distributed locking;
- `ambiguous_retry` governs only a recorded Waking with no authoritative `WakingResult`; known Waking outcomes continue to use ordinary retry policy;
- `ambiguous_retry` is a closed Summon-level `safe` / `unsafe` policy, defaulting to `safe` when no external-effect authority is declared and `unsafe` when any external-effect authority is declared; an explicit declaration overrides the default;
- GIWRI records what external authority arbitrary shell code was granted but does not infer a closed external-operation taxonomy or per-operation idempotency from process internals;
- exact substitution, physical content deduplication, and prior-evidence visibility are separate concepts;
- divergent branch state never merges implicitly;
- declared edges are one producer-to-consumer kind with optional value bindings; producer-side output policy activates edges from terminal dispositions;
- V1 multi-predecessor fan-in is an AND-join over ordinary declared bindings; compatible overlapping immutable projections may assert the same execution-view state, but fan-in never recursively merges divergent immutable tree values;
- **Preserve** makes immutable semantic values durably available under their content identities;
- **Record** establishes authoritative immutable historical facts/references;
- **Capture** imports mutable filesystem state by preserving its content and recording the observation; standalone Capture exists conceptually outside Ritual execution;
- **Promotion / Advance** explicitly selects an immutable project state as the next accepted anchor of a named maintained project-state lineage;
- historical existence is not lineage membership; successful execution is not Promotion;
- most recorded experimental states may remain unnamed forever while retaining ancestry to their nearest promoted anchor(s);
- named project-state lineages are represented by immutable selection/lifecycle history, not one last-writer-wins mutable head pointer;
- concurrent Promotions preserve divergent lineage heads until explicit reconciliation;
- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect; Promotion does not imply Publish and Publish does not imply Promotion;
- merge Publish captures the current destination, computes/records a merge result, and only then mutates the destination;
- force Publish bypasses reconciliation but not preservation: GIWRI-controlled displaced state must become recoverable immutable content before being made unreachable;
- the mutable project root is a working projection, not authoritative GIWRI state;
- **Interment/Resurrection** for project state apply to maintained named project-state lineages, not arbitrary immutable project snapshots;
- an unnamed branch with no continuation into an active named lineage may be derived as extinct/fossil history without an Interment event;
- **Resurrection** remains the named-lineage lifecycle term and is not a synonym for Publish or restoring remote bytes;
- payload-retention obligation, per-store residency policy, and observed physical placement remain separate from project-state genealogy/lifecycle;
- physical absence is never authoritative deletion intent;
- **Archive/Hydrate** are generic physical tiering/retrieval operations; **Embalm/Exhume** are their reserved GIWRI-facing metaphors;
- **Evict** removes a local copy while preservation remains satisfied elsewhere; **Reclaim** removes physical data no active preservation obligation requires this copy to satisfy;
- Archive/Embalm is preservation-first and must fail without local eviction if post-operation retention policy cannot be proven satisfied;
- a Waking has no ambient authority over Promotion, Interment, retention claims, raw CAS/object-store administration, Archive/Embalm, Evict, or Reclaim;
- nothing in authoritative logical history is fully erased merely because physical payload is reclaimed;
- each causal visit to a declared expansion site creates a distinct runtime expansion instance with authoritative finite membership before mapped children become eligible;
- mapped occurrence identity is distinct from content equality, optional mapped key, and ordinal position; duplicate values are valid while declared mapped keys must be unique within an expansion membership;
- each mapped occurrence creates an ordinary current Activation whose retry/revenance/reuse behavior follows the ordinary Activation/Waking model, including partial fan-out exact substitution and possible pre-Waking `input_conflicted` terminality;
- nested declared expansion composes recursively through ordinary expansion and Activation machinery rather than introducing a nested-specific runtime model;
- V1 gather is a population barrier over authoritative membership and terminal member dispositions; terminality is factual while acceptability is ordinary workflow computation;
- built-in population conveniences must be reproducible from Gather-exposed semantic values by an ordinary Summon rather than depending on hidden scheduler meaning;
- gather never implicitly merges divergent immutable state; reconciliation, aggregation, or selection remains explicit computation.

Normative sources include:

- [`technical-spec.md`](technical-spec.md)
- [`control-execution-semantics.md`](control-execution-semantics.md)
- [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md)
- [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md)
- [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md)
- [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md)
- [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md)
- [`workflow-definition-lineage.md`](workflow-definition-lineage.md)
- [`decentralized-project-state.md`](decentralized-project-state.md)
- [`execution-identity-and-environment.md`](execution-identity-and-environment.md)
- [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md)
- [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md)
- [`experimental-version-control.md`](experimental-version-control.md)
- [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md)
- [`operation-message-semantics.md`](operation-message-semantics.md)

---

# Requirements to settle before durable schema freeze

## 1. Merge-safe identities below `GraphInstanceId` — identity construction settled

The identity construction rule is now frozen and uniform:

> **Every independently created durable historical fact receives its own opaque UUIDv7. Every canonical immutable semantic value receives a versioned content-derived identity. Relationships are explicit records; child identities are not derived from parent IDs.**

This applies to Activations, Wakings, `ExecutionContinuation`s, Capture observations, Promotion/Advance and Interment/Resurrection events, Publish/effect attempts, runtime expansion instances, mapped occurrences, and other independently created typed durable observations.

UUID ordering is useful for indexing/locality only. It is not authoritative causal order, scheduler order, recurrence order, fan-out order, or lineage position. Machine-local row numbers, insertion order, scheduler sequence, PIDs, or parent-local counters cannot replace the durable UUID.

Copied observations retain identity and reconverge idempotently. Independently created observations receive distinct UUIDv7s even when their semantic fields match. Parent/child and other structural relationships are represented by explicit references.

The persistence model does not require durable IDs for ephemeral internal work that never becomes an authoritative historical fact. The exact point at which execution intent becomes authoritative is settled by requirement 10.

Concrete record layouts still need to carry these IDs, but merge-safe identity **construction itself is no longer a schema blocker**.

## 2. Wall-clock chronology and monotonic duration are distinct

Durable timing must preserve UTC wall-clock timestamps for chronology/correlation and monotonic elapsed measurements or recorded durations for queue/execution/record/effect intervals, with enough clock source/epoch metadata to avoid invalid comparisons.

> **Wall clock is for chronology and cross-system correlation. Monotonic time is for elapsed duration.**

## 3. Actor/origin identity is distinct from executor identity

`ExecutorInstanceId` identifies execution host/process context, not who/what initiated or authored work.

The persisted model needs a privacy-conscious principal/origin dimension capable of representing human initiator/author, agent author, automation/service origin, experiment/cohort ownership/labels, and provenance/trust origin independent of executor. The accepted principal-selection and attribution-strength semantics are defined in [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md).

Authority-bearing observations/effects must also be able to carry an optional immutable explanatory message where the operation family exposes that capability. Such messages are provenance annotations, not semantic values or control inputs; direct-invocation and Ritual-declared message source must remain distinguishable as specified in [`operation-message-semantics.md`](operation-message-semantics.md).

[The remainder of requirements 4–17, the non-blocking questions, and readiness criteria are unchanged from the prior schema-freeze checklist.]
