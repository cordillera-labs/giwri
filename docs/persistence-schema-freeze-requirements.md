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
- **Promotion / Advance** explicitly selects an immutable project state as the next accepted anchor of a named maintained project-state lineage;
- historical existence is not lineage membership; successful execution is not Promotion;
- most committed experimental states may remain unnamed forever while retaining ancestry to their nearest promoted anchor(s);
- named project-state lineages are represented by immutable selection/lifecycle history, not one last-writer-wins mutable head pointer;
- concurrent Promotions preserve divergent lineage heads until explicit reconciliation;
- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect; Promotion does not imply Publish and Publish does not imply Promotion;
- merge Publish captures the current destination, computes/commits a merge result, and only then mutates the destination;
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
- nothing in authoritative logical history is fully erased merely because physical payload is reclaimed.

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
- [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md)
- [`experimental-version-control.md`](experimental-version-control.md)

---

# Requirements to settle before durable schema freeze

## 1. Merge-safe identities below `GraphInstanceId`

Activations, Wakings, continuations, Capture/Publish observations, Promotion/lifecycle events, effect attempts, and other typed facts must survive decentralized copy/merge without identity collision or double-counting.

Before schema freeze GIWRI needs concrete identity construction for at least:

- Activation;
- Waking;
- `ExecutionContinuation`;
- typed event/observation records;
- Capture observation;
- Promotion/Advance event;
- Interment/Resurrection event;
- Publish/effect attempt;
- expansion/mapped occurrence records where applicable.

Machine-local row numbers, insertion order, scheduler sequence, or PIDs cannot be sole durable identity.

Copied observations retain identity. Independent new observations receive distinct identity even when their semantic/content fingerprints match.

## 2. Wall-clock chronology and monotonic duration are distinct

Durable timing must preserve UTC wall-clock timestamps for chronology/correlation and monotonic elapsed measurements or committed durations for queue/execution/commit/effect intervals, with enough clock source/epoch metadata to avoid invalid comparisons.

> **Wall clock is for chronology and cross-system correlation. Monotonic time is for elapsed duration.**

## 3. Actor/origin identity is distinct from executor identity

`ExecutorInstanceId` identifies execution host/process context, not who/what initiated or authored work.

The persisted model needs a privacy-conscious actor/origin dimension capable of representing human initiator/author, agent/tool author, automation/service origin, experiment/cohort ownership/labels, and provenance/trust origin independent of executor.

## 4. Interment history and retention obligations are distinct record families

Project-state Interment targets a maintained named project-state lineage, not arbitrary immutable snapshots.

An Interment record must preserve at least:

- named lineage identity;
- Interment identity;
- causal/selection frontier observed by the Interment;
- actor/origin/provenance where required;
- enough history to compare later-arriving concurrent Promotion events.

A payload-retention obligation separately needs stable claim identity, target logical content/object, preservation requirements, actor/origin/provenance where appropriate, explicit release of that identified claim, and coexistence with independent/concurrent claims.

Interment may release only implicit lineage-derived retention reasons. It cannot silently cancel independent explicit retention claims.

## 5. Physical placement and residency must not contaminate logical identity

The first persistence/storage design must distinguish logical content identity, authoritative history/retention obligations, store-local residency policy/configuration, observed/verified physical placement or replication attempts, and current degraded/missing status when required payload is no longer recoverable.

A future authority-complete replica may therefore be payload-sparse without changing historical meaning.

## 6. Canonical encoding and digest identity require version/domain agility

Long-lived content-derived identities must retain or imply canonicalization/semantic-schema version, digest algorithm/version, domain separation where appropriate, immutable-object verification on import/merge, and physical representation migration without semantic-identity loss.

## 7. Generic project-tree ancestry

GIWRI's project/source trees are first-class immutable states, not anonymous cache blobs.

The durable model must represent:

- exact immutable project-tree identity;
- parent project state(s);
- concurrent branch descendants;
- merge/recombination states with multiple parents;
- exact project state pinned by each GraphInstance;
- external-origin metadata such as Git commit identity without making Git authoritative;
- history sufficient to detect incompatible concurrent edits;
- Capture provenance and selected historical-state Materialize/Publish independent of Git.

The exact line-oriented/source merge algorithm is not a schema blocker.

## 8. Named project-state lineage and Promotion records

The schema must reserve a distinct project-state **selection** layer over immutable ancestry.

It must be able to represent:

- stable named project-state lineage identity;
- immutable Promotion/Advance event identity;
- exact immutable state selected by each Promotion;
- the observed lineage frontier/parent Promotion event(s) against which selection was made;
- actor/policy provenance for the selection;
- concurrent legitimate Promotions from one frontier without last-writer-wins collapse;
- derived current lineage heads/frontiers;
- explicit reconciliation/merge Promotion after divergence;
- ancestry from unnamed states back to one or more nearest named promoted anchors;
- Interment/Resurrection targeted at the named lineage and its observed frontier;
- separation between evaluator recommendation/score evidence and authoritative selection.

The schema must **not** require every committed state, successful Activation, failed candidate, or parallel branch to receive a named lineage identity.

The expected shape is sparse named anchors over a much larger immutable ancestry graph.

> **GIWRI preserves the population; Promotion records selection.**

## 9. Activation dataflow records

The schema must reconstruct, for every Activation, exact immutable semantic inputs, causal predecessor resolution/output slots, logical target/binding/access semantics, mapped/structured bindings, prior-evidence visibility, effective semantic execution envelope, whether resolution came from Waking(s) or substitution, final exposed outputs, and substitution source where applicable.

A retry points to the same immutable resolved input set as its Activation. A new/revenant Activation receives a newly resolved set.

## 10. Commit and result lifecycle records

CAS object presence is not authoritative history. The schema must distinguish Waking creation/start, process terminal observation, contract validation, terminal classification, harvest/persistence policy, candidate immutable-object durability, `WakingResult` commit, and `ActivationResolution` commit.

Retries append evidence rather than overwriting attempts.

## 11. Capture records

Capture is an observable mutable-to-immutable boundary operation that inherently commits.

The persisted model must record captured immutable tree/content, portable external source/root/scope evidence, reason/origin where useful, actor/timestamp evidence, project ancestry relationship, and distinct Capture observation identity even when several Captures point to identical content.

Standalone Capture must not require fake GraphInstance/Activation/Waking identities.

## 12. Publish and preservation-first effect records

Publish is an explicit immutable-to-external-mutable effect.

The schema must represent immutable source state/value, external destination/scope, semantic mode, expected/common base where required, captured destination pre-state, merge result identity, Publish/effect-attempt identity, outcome including ambiguity, actor/origin/executor evidence, verification of managed destination projection, and linkage to preserved displaced state.

Promotion/Advance identity is not a Publish record. A state may be Promoted without Publish or Published without Promotion.

## 13. External-effect ambiguity, idempotency, and retry safety

GIWRI cannot guarantee generic exactly-once behavior for mutable external reality.

The record model needs effect resource/operation identity, effect-attempt identity, associated Activation/Waking or standalone operation identity, explicit ambiguous/unknown state, idempotency/deduplication strategy where available, retry-safety basis, and optional compensation/recovery linkage.

## 14. Archive/Hydrate abstraction must be reservable without making remote storage V1

Minimal V1 does not need remote storage, Embalm/Exhume, provider-aware retention, or promised payloads.

However, the first storage/persistence abstractions must leave room for Archive/ReplicationAttempt, HydrateAttempt, and Evict/ReclaimAttempt records carrying logical payload identity, physical stores/providers, policy evaluation, integrity verification, and outcome.

An Embalm operation must prove required qualifying remote copies before local eviction becomes legal. Failure/ambiguity leaves the local source payload intact.

## 15. Mapped collection/gather identity remains a separate schema blocker

The high-level mapped-expansion architecture is settled, but exact mapped occurrence identity, duplicate/reorder semantics, collection membership, gather completion, and nested-map representation still require their focused freeze.

---

# Important questions that are not schema blockers

The following remain intentionally open without preventing implementation of the skeleton:

- exact Ritual TOML/DSL syntax;
- exact CLI spelling for Capture, Promotion/Advance, Publish, Interment/Resurrection, merge, force, or inspection;
- exact naming rules for named project-state lineages;
- exact user-facing terms/rendering for extinct/fossil clades;
- exact CLI selectors/options for Embalm/Exhume;
- exact retention-policy language and storage-provider configuration;
- GUI workflow/project-history/phylogeny editing;
- hosted synchronization/wire protocols;
- remote Archive/Hydrate implementation;
- partial/lazy clones and remote materialization;
- cryptographic signing/trust roots;
- simulator/statistical-analysis APIs;
- sophisticated source-aware merge algorithms;
- content-defined chunking/delta packing;
- physical database/object-store engine layout;
- Linux mount implementation details;
- future clean/prune behavior for destination-only files.

A top-level project UUID is also not assumed necessary. Shared immutable ancestry may be sufficient until concrete policy/trust/grafting requirements show otherwise.

---

# Readiness criterion

GIWRI is ready to implement the local skeleton now.

The first durable schema should be treated as frozen only when conformance fixtures demonstrate at least that:

1. independent replicas create new history without identity collision;
2. copied history reconverges idempotently;
3. duration measurement survives wall-clock adjustment;
4. actor, executor, and environment dimensions remain distinguishable;
5. arbitrary committed states exist without being assigned generic live/interred state;
6. Promotion explicitly selects a state into a named lineage without deleting siblings;
7. concurrent Promotions preserve divergent lineage heads;
8. nearest named anchor ancestry remains reconstructable for unnamed failed/parallel descendants;
9. concurrent Interment and Promotion create explicit lifecycle ambiguity rather than last-writer-wins;
10. Interment cannot erase project-state ancestry or cancel independent retention obligations;
11. old versioned identities remain interpretable/verifiable;
12. arbitrary project/source states branch/merge without depending on external Git history;
13. every Activation's exact immutable input routing and resolution is reconstructable;
14. retry cannot silently consume a newly committed branch state;
15. exact substitution remains distinct from content deduplication and produces a current ActivationResolution;
16. Capture can commit external/manual state without a GraphInstance;
17. Promotion and Publish remain separate authoritative events;
18. merge Publish preserves/captures the destination and commits the merge result before external mutation;
19. force Publish cannot make GIWRI-displaced state unrecoverable;
20. ambiguous external effects remain explicit rather than being retried as if known-failed;
21. the local object/materialization interfaces do not require logical content to be permanently tied to one physical store/path;
22. workflow Wakings cannot obtain selection/lifecycle/storage-admin authority by invoking GIWRI from inside the sandbox;
23. mapped expansion/collection/gather identities satisfy their separately required conformance cases.

Remote/tiered-storage conformance can arrive later, but before that feature ships it must additionally prove the cases in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).

The goal is not to design every future feature before writing code. It is to make sure the first bones are shaped so later systems do not have to break them to learn from the dead.
