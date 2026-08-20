# Persistence schema-freeze requirements

GIWRI's architecture is now specific enough to begin implementing the execution skeleton, definition-history store, logical CAS, immutable dataflow model, mutable/immutable filesystem boundary, and local lifecycle/storage administration. The remaining risk is no longer architectural incoherence; it is omitting durable record shapes or abstraction boundaries that would later be expensive to retrofit.

This document is a **schema-freeze checklist**, not a new subsystem proposal.

## Already-settled architectural commitments

The following are established constraints rather than storage-format questions:

- **Boring execution kernel, rich immutable evidence.**
- **Preserve observations; recompute interpretations.**
- workflow definitions have immutable exact revisions plus longitudinal lineage that may branch/merge;
- execution pins exact normalized definition/configuration rather than following mutable source;
- project evidence follows decentralized-VCS principles and copied observations reconverge by stable identity;
- GraphInstance continuation ancestry is explicit: root continuation, child continuation on resume, sibling continuations on divergent resume;
- **immutable state is shared; mutable execution state is private; shared mutable state is an explicit effect;**
- `ContentDigest` semantic identity is separate from `StorageObjectId` physical representation;
- logical CAS, physical object storage, authoritative history storage, and process materialization are separate roles;
- directory binding scope recurses by definition; `edit`, `output`, and `scratch` have distinct origin/lifecycle semantics;
- **data flows through the graph by immutable value reference, never by mutable pathname or “latest result”;**
- every Activation has a reconstructable immutable resolved input set before reuse planning/execution;
- retries preserve that resolved input set; revenant Activations resolve inputs anew;
- `WakingResult` and `ActivationResolution` are separate semantic roles;
- exact substitution, physical content deduplication, and prior-evidence visibility are separate concepts;
- divergent branch state never merges implicitly;
- **Commit** establishes authoritative immutable GIWRI history;
- **Capture** imports mutable filesystem state and inherently commits it; standalone Capture exists conceptually outside Ritual execution;
- **Materialize** reconstructs immutable state into a private Waking execution view;
- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect;
- merge Publish captures the current destination, computes/commits a merge result, and only then mutates the destination;
- force Publish bypasses reconciliation but not preservation: GIWRI-controlled displaced state must become recoverable immutable content before being made unreachable;
- the mutable project root is a working projection, not authoritative GIWRI state;
- **Interment/Resurrection** are logical lifecycle-history operations and are not physical storage operations;
- **Resurrection** remains the Interment-history term and is not a synonym for Publish or for restoring remote bytes;
- logical liveness, payload-retention obligation, per-store residency policy, and observed physical placement are separate dimensions;
- physical absence is never authoritative deletion intent;
- **Archive/Hydrate** are generic physical tiering/retrieval operations; **Embalm/Exhume** are their reserved GIWRI-facing metaphors;
- **Evict** removes a local copy while preservation remains satisfied elsewhere; **Reclaim** removes physical data no active preservation obligation requires this copy to satisfy;
- Archive/Embalm is preservation-first and must fail without local eviction if post-operation retention policy cannot be proven satisfied;
- a Waking has no ambient authority over Interment, retention claims, raw CAS/object-store administration, Archive/Embalm, Evict, or Reclaim;
- nothing in authoritative logical history is fully erased merely because physical payload is reclaimed.

Normative sources include:

- [`technical-spec.md`](technical-spec.md)
- [`control-execution-semantics.md`](control-execution-semantics.md)
- [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md)
- [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md)
- [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md)
- [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md)
- [`workflow-definition-lineage.md`](workflow-definition-lineage.md)
- [`decentralized-project-state.md`](decentralized-project-state.md)
- [`execution-identity-and-environment.md`](execution-identity-and-environment.md)
- [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md)
- [`experimental-version-control.md`](experimental-version-control.md)

---

# Requirements to settle before durable schema freeze

## 1. Merge-safe identities below `GraphInstanceId`

Activations, Wakings, continuations, Capture/Publish observations, effect attempts, and other typed facts must survive decentralized copy/merge without identity collision or double-counting.

Before schema freeze GIWRI needs concrete identity construction for at least:

- Activation;
- Waking;
- `ExecutionContinuation`;
- typed event/observation records;
- Capture observation;
- Publish/effect attempt;
- expansion/mapped occurrence records where applicable.

Machine-local row numbers, insertion order, scheduler sequence, or PIDs cannot be sole durable identity.

Copied observations retain identity. Independent new observations receive distinct identity even when their semantic/content fingerprints match.

## 2. Wall-clock chronology and monotonic duration are distinct

Durable timing must preserve:

- UTC wall-clock timestamps for chronology/correlation;
- monotonic elapsed measurements or committed durations for queue/execution/commit/effect intervals;
- enough clock epoch/source metadata to avoid comparing unrelated monotonic origins;
- uncertainty/source metadata where useful for cross-machine chronology.

> **Wall clock is for chronology and cross-system correlation. Monotonic time is for elapsed duration.**

## 3. Actor/origin identity is distinct from executor identity

`ExecutorInstanceId` identifies the pseudonymous execution host/process context, not who/what initiated or authored work.

The persisted model needs a privacy-conscious actor/origin dimension capable of representing, where known:

- human initiator/author;
- agent/tool author;
- automation/service origin;
- experiment/cohort ownership/labels;
- provenance/trust origin independent of executor.

No comprehensive authentication/organization system is required for V1; the record model merely must not overload host identity.

## 4. Interment history and retention obligations are distinct record families

Logical Interment and physical payload retention solve different problems and must not share one overloaded `deleted/retained` flag.

An Interment tombstone/history record must preserve enough information to recognize the logical target and compare later-arriving causal history, including target identity/type/scope, Interment identity, causal parent/frontier, and versioned identity information needed for convergence.

A payload-retention obligation must separately be able to express, conceptually:

- target logical content/object;
- stable claim identity;
- preservation requirements such as qualifying durable-copy count/storage constraints;
- actor/origin/provenance where appropriate;
- explicit release of that identified claim rather than mutation by absence;
- coexistence with other independent/concurrent claims.

An Interment cannot silently cancel an independent retention claim. Releasing one retention claim cannot cancel another.

The exact type names and policy language remain open.

## 5. Physical placement and residency must not contaminate logical identity

The first persistence/storage design must leave room to distinguish:

- logical content identity;
- authoritative history and retention obligations;
- store-local residency policy/configuration;
- observed/verified physical placement or replication attempts;
- current degraded/missing status when a required payload is no longer recoverable.

Per-store residency preferences generally remain local administrative state rather than replicated project-history truth.

Physical placement observations are evidence about storage reality, not eternal assertions. A provider may later fail.

A future authority-complete replica may therefore be payload-sparse without changing historical meaning.

## 6. Canonical encoding and digest identity require version/domain agility

Long-lived content-derived identities must retain or imply:

- canonicalization/semantic-schema version;
- digest algorithm/version;
- domain separation where appropriate;
- immutable-object verification on import/merge;
- physical representation migration without semantic-identity loss.

This applies to logical content, Merkle structures, execution-envelope fingerprints, and other content-derived semantic identities.

## 7. Generic project-tree ancestry

GIWRI's project/source trees are first-class immutable states, not anonymous cache blobs.

The durable model must represent:

- exact immutable project-tree identity;
- parent project state(s);
- concurrent branch descendants;
- merge states with multiple parents;
- exact project state pinned by each GraphInstance;
- external-origin metadata such as Git commit identity without making Git authoritative;
- history sufficient to detect incompatible concurrent edits;
- Capture provenance and selected historical-state Materialize/Publish independent of Git.

The exact line-oriented/source merge algorithm is not a schema blocker.

## 8. Activation dataflow records

The dataflow freeze requires concrete record-level answers for the immutable bridge between graph topology and Waking execution.

The schema must be able to answer, for every Activation:

- which exact immutable semantic values were selected as inputs;
- which causal predecessor resolution/output slot supplied each value;
- which logical target path/binding/access semantics applied;
- which mapped item or structured binding contributed where applicable;
- which prior-evidence bindings were visible;
- which effective semantic execution envelope was used for reuse/fault compatibility;
- whether the Activation resolved through physical Waking(s) or exact substitution;
- which semantic values the final `ActivationResolution` exposed downstream;
- which historical result supplied an exact substitution when one occurred.

The exact type names remain open (`ResolvedInputSet`, `ResolvedInputBinding`, etc.), but these distinctions do not.

A retry must point to the same immutable resolved input set as its Activation. A new/revenant Activation gets a newly resolved set.

## 9. Commit and result lifecycle records

CAS object presence is not authoritative history. The schema must represent the semantic commit boundary.

At minimum, execution history must distinguish:

1. Waking created/started;
2. process terminal observation;
3. output/result contract validation;
4. terminal outcome classification;
5. selected harvest/persistence policy;
6. candidate immutable objects made durable;
7. authoritative `WakingResult` commit;
8. `ActivationResolution` commit.

Retries append new Waking evidence rather than overwriting prior attempts.

A crash before authoritative result commit leaves unresolved/interrupted work even if unreferenced CAS objects were written.

## 10. Capture records

Capture is not merely “calculate a tree digest.” It is an observable mutable-to-immutable boundary operation that inherently commits.

The persisted model needs to represent enough to answer:

- which immutable tree/content was captured;
- what external source/root/scope was observed, using portable/safe references rather than assuming one machine path is universal identity;
- why the capture occurred (manual, GraphInstance input, pre-Publish preservation, etc.) where useful without making those example labels mandatory schema vocabulary;
- actor/origin and timestamp evidence;
- source/project ancestry relationship when the capture becomes a new project-state revision;
- whether multiple captures point to identical content while remaining distinct observations.

Standalone Capture must not require fake GraphInstance/Activation/Waking identities.

## 11. Publish and preservation-first effect records

Publish is an explicit immutable-to-external-mutable effect.

The schema must represent enough to reconstruct:

- immutable source state/value;
- external destination/scope;
- semantic Publish mode (safe/create-only, merge, force, or equivalent);
- expected/common base where merge/managed transition semantics require one;
- captured/prepared destination pre-state used for preservation;
- merge result identity when merge mode creates one;
- Publish/effect-attempt identity;
- effect outcome state (`confirmed`, `failed`, `unknown` or equivalent);
- actor/origin/executor evidence;
- whether the managed destination projection was verified after application;
- linkage to preserved displaced state for recovery/inspection.

Merge mode must be able to record that its resulting immutable state was committed before external mutation.

Force mode must be able to prove that reconciliation was bypassed **without** bypassing displaced-state preservation.

Publish should use/drive the generic external-effect model rather than create an untyped one-off exception.

## 12. External-effect ambiguity, idempotency, and retry safety

GIWRI cannot guarantee generic exactly-once behavior for mutable external reality, including Publish under process/system failure.

The record model needs:

- effect resource/operation identity;
- effect-attempt identity;
- associated Activation/Waking or standalone operation identity;
- effect state including an explicit ambiguous/unknown state;
- idempotency/deduplication strategy where available;
- retry-safety basis;
- optional compensation/recovery linkage.

Automatic retry after an ambiguous effect is forbidden unless an explicit safety basis permits it.

Publish is a concrete conformance case for this generic design.

## 13. Archive/Hydrate abstraction must be reservable without making remote storage V1

Minimal V1 does not need remote storage, Embalm/Exhume, provider-aware retention, or promised payloads.

However, the first storage/persistence abstractions must not require later remote support to redefine logical identity or Waking semantics.

The architecture needs room for later records/observations conceptually equivalent to:

```text
Archive/ReplicationAttempt
    logical payload identity
    source/target physical store identities
    retention policy evaluated
    provider durability acknowledgement
    integrity verification result
    outcome

HydrateAttempt
    logical payload identity
    provider selected
    integrity verification
    local destination store
    outcome

Evict/ReclaimAttempt
    logical payload identity
    store whose copy is removed
    active retention-policy evaluation
    pre/post placement assessment
    outcome
```

Exact records may be consolidated or represented differently; these distinctions must remain expressible.

An Embalm operation must be able to prove that required qualifying remote copies were established and verified before local eviction became legal.

A failed/ambiguous archive operation must leave the local source payload intact when retention requirements are not proven satisfied.

## 14. Mapped collection/gather identity remains a separate schema blocker

The high-level mapped-expansion architecture is settled, but exact mapped occurrence identity, duplicate/reorder semantics, collection membership, gather completion, and nested-map representation still require their focused freeze.

This state-transition work does not remove that blocker. It does constrain it: mapped children must still receive ordinary immutable resolved input values, and committed expansion membership must drive resume.

---

# Important questions that are not schema blockers

The following remain intentionally open without preventing implementation of the skeleton:

- exact Ritual TOML/DSL syntax;
- exact CLI spelling for Capture, Publish, historical-state selection, merge, force, or inspection;
- exact CLI selectors/options for Embalm/Exhume;
- exact retention-policy language and storage-provider configuration;
- GUI workflow/project-history editing;
- hosted synchronization/wire protocols;
- remote Archive/Hydrate implementation;
- partial/lazy clones and remote materialization;
- cryptographic signing/trust roots;
- simulator/statistical-analysis APIs;
- exact mnemonic dictionaries;
- sophisticated source-aware merge algorithms;
- content-defined chunking/delta packing;
- physical database/object-store engine layout;
- Linux mount implementation details;
- future clean/prune behavior for destination-only files.

A top-level project UUID is also not assumed necessary. Shared immutable ancestry may be sufficient until concrete policy/trust/grafting requirements show otherwise.

---

# Readiness criterion

GIWRI is ready to implement the local skeleton now.

The first durable schema should be treated as frozen only when the requirements above have concrete record-level answers and conformance fixtures demonstrate at least that:

1. independent replicas create new history without identity collision;
2. copied history reconverges idempotently;
3. duration measurement survives wall-clock adjustment;
4. actor, executor, and environment dimensions remain distinguishable;
5. reclamation cannot erase convergence-critical history/tombstones;
6. Interment cannot silently cancel independent retention obligations;
7. old versioned identities remain interpretable/verifiable;
8. arbitrary project/source states branch/merge without depending on external Git history;
9. every Activation's exact immutable input routing and resolution is reconstructable;
10. retry cannot silently consume a newly committed branch state;
11. exact substitution remains distinct from content deduplication and produces a current ActivationResolution;
12. Capture can commit external/manual state without a GraphInstance;
13. merge Publish preserves/captures the destination and commits the merge result before external mutation;
14. force Publish cannot make GIWRI-displaced state unrecoverable;
15. ambiguous external effects remain explicit rather than being retried as if known-failed;
16. the local object/materialization interfaces do not require logical content to be permanently tied to one physical store/path;
17. workflow Wakings cannot obtain lifecycle/storage-admin authority by invoking GIWRI from inside the sandbox;
18. mapped expansion/collection/gather identities satisfy their separately required conformance cases.

Remote/tiered-storage conformance can arrive later, but before that feature ships it must additionally prove the cases in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md), especially preservation-first Embalm, independent retention claims, physical-absence non-propagation, and Hydrate-before-Materialize behavior.

The goal is not to design every future feature before writing code. It is to make sure the first bones are shaped so later systems do not have to break them to learn from the dead.
