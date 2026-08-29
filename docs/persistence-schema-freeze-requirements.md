# Persistence schema-freeze requirements

GIWRI's architecture is specific enough to implement the execution skeleton, history model, logical CAS, RecordRegistry, immutable dataflow model, mutable/immutable filesystem boundary, project-state ancestry/selection model, and local lifecycle/storage administration. The remaining risk is no longer free-form architectural incoherence; it is omitting durable record shapes, violating accepted boundaries during implementation, or failing conformance obligations that would later be expensive to retrofit.

This document is a **schema-freeze checklist**, not a new subsystem proposal. The history/persistence questions settled during PR #16 are now frozen by the accepted history, RecordRegistry, and crash-durability documents; broader project-state and execution record requirements below remain implementation-facing obligations where their narrower normative documents do not already freeze the exact answer.

## Already-settled architectural commitments

The following are established constraints rather than storage-format questions:

- **Boring execution kernel, rich immutable evidence.**
- **Preserve observations; recompute interpretations.**
- workflow definitions have immutable exact revisions plus longitudinal history that may branch/merge;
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
- **immutable state is shared; mutable execution state is private; external authority is explicit; filesystem mutation crosses through Capture/Publish rather than Waking bindings;**
- `ContentDigest` semantic identity is separate from `StorageObjectId` physical representation;
- GIWRI has one logical CAS for immutable content, including canonical authority-record bodies; physical object storage, RecordRegistry authority admission, and process materialization are separate roles;
- `RecordRegistry` establishes authoritative `RecordId -> ContentDigest<canonical-record-body>` admission and is not a second canonical byte store;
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
- when one terminal Waking determines the final semantic fate of the Activation, the `WakingResult` and corresponding `ActivationResolution` or terminal disposition record atomically in one local RecordRegistry transaction; retryable results may leave the Activation unresolved;
- a pre-Waking input conflict instead records its conflict fact and `input_conflicted` terminal disposition atomically without creating a `WakingResult`;
- crash consistency is local ordering, while independently resumed sibling continuations are preserved and reconciled later rather than prevented with distributed locking;
- `ambiguous_retry` governs only a recorded Waking with no authoritative `WakingResult`; known Waking outcomes continue to use ordinary retry policy;
- `ambiguous_retry` is a closed Summon-level `safe` / `unsafe` policy, defaulting to `safe` when no Waking external-effect authority is granted and `unsafe` when any is granted; today that authority is the effect-capable capability set of the resolved Runtime, with future typed effect interfaces joining the same set; an explicit declaration overrides the default;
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
- **Publish** applies selected immutable state to an external mutable filesystem as an engine-side external transition; it is not Waking effect authority. Promotion does not imply Publish and Publish does not imply Promotion;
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
- [`history-identity-vocabulary.md`](history-identity-vocabulary.md)
- [`ritual-revision-tethering-semantics.md`](ritual-revision-tethering-semantics.md)
- [`bloodline-advancement-semantics.md`](bloodline-advancement-semantics.md)
- [`history-authority-record-shape-sketch.md`](history-authority-record-shape-sketch.md)
- [`record-registry-semantics.md`](record-registry-semantics.md)
- [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md)
- [`decentralized-project-state.md`](decentralized-project-state.md)
- [`execution-identity-and-environment.md`](execution-identity-and-environment.md)
- [`effect-authority-semantics.md`](effect-authority-semantics.md)
- [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md)
- [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md)
- [`experimental-version-control.md`](experimental-version-control.md)

---

# Durable schema requirements and conformance obligations

## 1. Merge-safe identities below `GraphInstanceId` — identity construction settled

The identity construction rule is now frozen and uniform:

> **Every independently created durable historical fact receives its own opaque UUIDv7. Every canonical immutable semantic value receives a versioned content-derived identity. Relationships are explicit records; child identities are not derived from parent IDs.**

This applies to Activations, Wakings, `ExecutionContinuation`s, Capture observations, Promotion/Advance and Interment/Resurrection events, Publish attempts and Waking-effect-authority observations, runtime expansion instances, mapped occurrences, and other independently created typed durable observations.

UUID ordering is useful for indexing/locality only. It is not authoritative causal order, scheduler order, recurrence order, fan-out order, or lineage position. Machine-local row numbers, insertion order, scheduler sequence, PIDs, or parent-local counters cannot replace the durable UUID.

Copied observations retain identity and reconverge idempotently. Independently created observations receive distinct UUIDv7s even when their semantic fields match. Parent/child and other structural relationships are represented by explicit references.

The persistence model does not require durable IDs for ephemeral internal work that never becomes an authoritative historical fact. The exact point at which execution intent becomes authoritative is settled by requirement 10.

Concrete record layouts still need to carry these IDs, but merge-safe identity **construction itself is no longer a schema blocker**.

## 2. Wall-clock chronology and monotonic duration are distinct

Durable timing must preserve UTC wall-clock timestamps for chronology/correlation and monotonic elapsed measurements or recorded durations for queue/execution/record/effect intervals, with enough clock source/epoch metadata to avoid invalid comparisons.

> **Wall clock is for chronology and cross-system correlation. Monotonic time is for elapsed duration.**

The accepted V1 observation timing representation and clock-quality semantics are defined in [`observation-timing-semantics.md`](observation-timing-semantics.md); physical field decomposition remains an implementation choice.

## 3. Actor/origin identity is distinct from executor identity

`ExecutorInstanceId` identifies execution host/process context, not who/what initiated or authored work.

The persisted model needs a privacy-conscious actor/origin dimension capable of representing human initiator/author, agent/tool author, service origin, experiment/cohort ownership/labels, and provenance/trust origin independent of executor. The settled principal model ([`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md)) decomposes this into principal identity (human/agent/service), invocation cause, and attribution strength. History authority observations use the common `AuthorityContext` shape accepted in [`history-authority-record-shape-sketch.md`](history-authority-record-shape-sketch.md).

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

## 6. Canonical encoding and digest identity — encoding contract settled

The identity class was already settled: canonical immutable semantic values use deterministic content-derived identities, and equal canonical content intentionally converges to one semantic identity.

The durable encoding contract is now also settled:

- **BLAKE3 is the content digest algorithm**, applied under per-identity-class domain separation using key-derivation context strings (for example `giwri:v1:file-content`, `giwri:v1:tree`, `giwri:v1:normalized-definition`). The canonicalization/semantic-schema version is part of the domain context or the digested bytes, never carried only alongside the digest.
- `ContentDigest` is persisted as an explicit versioned structure — domain, algorithm/version, digest bytes — with a canonical string rendering of the form `<domain>:<algo>:<hex>`. GIWRI does not adopt an external multiformat encoding.
- **Raw byte content digests as raw bytes with no canonicalization.** This covers file payloads and the exact authored definition text: byte-identical content has identical identity.
- **Structured canonical semantic values encode with RFC 8785 canonical JSON (JCS) before digesting.** This covers normalized definition revisions, preserved collection values, canonical authority-record bodies, and other canonical records. Non-finite floats are rejected at validation before a value can become canonical.
- **Immutable directory/state trees use a minimal versioned Merkle tree record**: entries sorted bytewise by name, each carrying the name, a small closed entry kind, and the child `ContentDigest`, canonically encoded and digested under the tree domain.
- **TOML remains the human authoring surface only.** An authored definition's exact **document snapshot** identity digests the root document's raw bytes under the `definition-text` domain; normalization parses each semantic domain of the authored text (Ritual, fault overlay, run metadata) into its own canonical semantic value whose identity follows the JCS rule under that domain's digest context. A change confined to one domain changes the document snapshot but not another domain's normalized identity. The execution kernel consumes canonical values and digests and never depends on the authoring format. (See requirement 17 for the RitualRevision record that ties these identities together.)

A digest match for the same canonical value is ordinary convergence/deduplication. A digest collision between different canonical values is an integrity failure and must never silently collapse them. For historical observation families, content equality does not substitute for observation identity or provenance: independently created observations remain distinct even when every referenced content digest is equal.

JCS conformance and the canonical tree encoding must be pinned by fixtures — including published RFC 8785 test vectors — rather than by whichever serializer behavior the first implementation happens to exhibit. Physical representation migration mechanics must preserve semantic identity.

## 7. Generic project-tree ancestry

GIWRI's project/source trees are first-class immutable states, not anonymous cache blobs.

The durable model must represent:

- exact immutable project-tree identity;
- parent project state(s);
- concurrent branch descendants;
- merge/recombination states with multiple parents;
- exact project state pinned by each GraphInstance;
- external-origin metadata such as Git revision identity without making Git authoritative;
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

The schema must **not** require every recorded state, successful Activation, failed candidate, or parallel branch to receive a named lineage identity.

The expected shape is sparse named anchors over a much larger immutable ancestry graph.

> **GIWRI preserves the population; Promotion records selection.**

## 9. Activation dataflow records

For every Activation that resolves successfully, the schema must reconstruct the exact immutable semantic inputs, causal predecessor resolution/output slots, logical target/binding/access semantics, mapped/structured bindings, prior-evidence visibility, effective semantic execution envelope, whether resolution came from Waking(s) or substitution, final exposed outputs, and substitution source where applicable.

For every Activation whose input assembly conflicts, the schema must instead reconstruct the exact incoming immutable facts that were considered: source references and source classes, target paths/scopes, access semantics, exact immutable values, and a deterministic conflict witness sufficient to explain why no coherent execution view existed. This conflict record is not a fake successful `ResolvedInputSet`.

A retry points to the same immutable resolved input set as its Activation. A new/revenant Activation resolves inputs anew. An input-conflicted Activation has no Waking to retry.

## 10. Preservation, recording, and result lifecycle — crash behavior settled

The behavioral lifecycle is now frozen around a minimal ordinary-record model rather than a dedicated transition event stream.

> **Record authority before action; Preserve content before Record references.**

The first durable schema must preserve these boundaries:

- input assembly happens before reuse planning and may terminalize an Activation as `input_conflicted` without creating a Waking;
- a pre-Waking input conflict atomically records durable conflict evidence plus the `input_conflicted` terminal disposition, and all referenced immutable content must satisfy the local durability contract first;
- pre-launch reuse planning, immutable-input retrieval, sandbox preparation, and materialization of a coherent `ResolvedInputSet` may occur without creating a Waking historical fact;
- recording the Waking itself is the launch-authorization boundary, immediately before GIWRI may spawn user code;
- no user process is deliberately spawned before its Waking is durably authoritative;
- a recorded Waking without a `WakingResult` is potentially executed and therefore cannot be replayed as though it definitely never started;
- `WakingResult` is the terminal physical-attempt fact and carries or references process outcome, terminal classification, contract-validation result, retained evidence, timing/duration, and harvested output references as applicable;
- ordinary node failures record a `WakingResult` when the engine remains capable of recording authoritative history; inability of GIWRI itself to record one is engine crash/correctness failure rather than a workflow outcome class;
- input conflict is not represented as a `WakingResult` because no physical attempt exists;
- all immutable content referenced by an authoritative result or conflict fact must satisfy the local durability contract before those records become authoritative;
- unreachable immutable objects left by interrupted insertion are non-authoritative and reclaimable;
- when a terminal Waking directly determines the final semantic fate of the Activation, its `WakingResult` and corresponding `ActivationResolution` or terminal disposition record atomically in one local RecordRegistry transaction;
- a retryable `WakingResult` may record while the Activation remains unresolved;
- an incomplete Waking follows the effective `ambiguous_retry` contract: private/no-effect execution defaults to replayable, while any declared external-effect authority defaults to non-replayable unless the workflow author explicitly declares `safe`;
- lifecycle state is reconstructed from the existence/absence of input-conflict, `Waking`, `WakingResult`, `ActivationResolution`, and terminal-disposition facts rather than a separate queued/running/retrying transition log;
- independent sibling continuations are not prevented with distributed locking; their divergent observations remain valid history for later reconciliation.

The core inferred states are therefore:

```text
Activation exists, no Waking, no terminal disposition
    -> no physical attempt is authorized yet

input-conflict fact + input_conflicted terminal disposition
    -> immutable input facts contradicted before execution; no Waking is expected

Waking exists, no WakingResult
    -> physical attempt may have executed; terminal outcome is incomplete/ambiguous

WakingResult exists, Activation unresolved
    -> one terminal attempt is known; another Waking may still be permitted

ActivationResolution exists
    -> Activation resolved for downstream semantic dataflow

terminal disposition exists without ActivationResolution
    -> Activation terminal without a semantic result value
```

The concrete database table/record decomposition may still choose to co-locate fields where convenient, but it must not introduce extra lifecycle semantics or require a fine-grained event log to recover these states.

Crash-injection conformance is part of durable implementation readiness: implementations must interrupt the engine around input-conflict Record, Waking Record, process spawn/execution, CAS insertion, `WakingResult` Record, Activation terminal Record, and downstream eligibility and prove no authoritative success is inferred from stray bytes or missing records, no user process is deliberately spawned without a durable Waking, referenced content precedes semantic authority, and downstream work never consumes a partially Recorded result.

The complete local durability semantics are frozen in [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md).

## 11. Capture records

Capture is an observable mutable-to-immutable boundary operation that inherently preserves the observed content and records the Capture observation.

The persisted model must record captured immutable tree/content, portable external source/root/scope evidence, reason/origin where useful, actor/timestamp evidence, project ancestry relationship, and distinct Capture observation identity even when several Captures point to identical content.

Standalone Capture must not require fake GraphInstance/Activation/Waking identities.

## 12. Publish and preservation-first effect records

Publish is an explicit immutable-to-external-mutable effect.

The schema must represent immutable source state/value, external destination/scope, semantic mode, expected/common base where required, captured destination pre-state, merge result identity, Publish/effect-attempt identity, outcome including ambiguity, actor/origin/executor evidence, verification of managed destination projection, and linkage to preserved displaced state.

Promotion/Advance identity is not a Publish record. A state may be Promoted without Publish or Published without Promotion.

## 13. External-effect ambiguity and `ambiguous_retry` — behavior settled

GIWRI cannot guarantee generic exactly-once behavior for arbitrary shell code that has authority over external mutable reality.

The behavioral contract is deliberately small:

- a recorded Waking with no authoritative `WakingResult` is the ambiguous state;
- known terminal `WakingResult`s use ordinary retry policy and are outside `ambiguous_retry`;
- `ambiguous_retry` is a closed Summon-level policy with exactly `safe` and `unsafe`;
- no declared external-effect authority defaults the effective value to `safe`;
- any declared authority capable of changing external mutable reality defaults the effective value to `unsafe`;
- an explicit declaration overrides the default;
- `safe` means GIWRI may abandon/fence the incomplete Waking and create another Waking under ordinary recovery/retry limits;
- `unsafe` means GIWRI must not automatically replay the Summon merely by assuming that the prior process did not execute.

The first durable schema therefore needs to preserve or reconstruct the effective external-effect authority and effective `ambiguous_retry` value that governed the Waking, plus enough provenance to explain a later automatic replay or refusal to replay. It does **not** require a generic external-operation identity, per-operation idempotency classification, deduplication-key model, or compensation protocol for arbitrary shell commands.

GIWRI records what authority it granted; it does not pretend to know what arbitrary code did with that authority. See [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md).

## 14. Archive/Hydrate abstraction must be reservable without making remote storage V1

Minimal V1 does not need remote storage, Embalm/Exhume, provider-aware retention, or promised payloads.

However, the first storage/persistence abstractions must leave room for Archive/ReplicationAttempt, HydrateAttempt, and Evict/ReclaimAttempt records carrying logical payload identity, physical stores/providers, policy evaluation, integrity verification, and outcome.

An Embalm operation must prove required qualifying remote copies before local eviction becomes legal. Failure/ambiguity leaves the local source payload intact.

## 15. Mapped expansion/gather record shape — V1 encoding settled

The fan-out control semantics and V1 `GatherPopulation` encoding are settled. [`gather-population-record-encoding.md`](gather-population-record-encoding.md) freezes the canonical member shape, terminal-disposition vocabulary, slot-map key sets, whole-member canonical ordering, digest domains, typed detail registry, and workspace encoder ownership.

The first schema must represent at least:

- stable authored expansion-site identity;
- merge-safe runtime expansion-instance identity for each causal visit;
- the exact preserved finite collection value/result that drove the visit;
- authoritative membership recorded before any mapped child becomes eligible;
- mapped occurrence identity scoped to the expansion instance and distinct from content equality, key, and ordinal;
- mapped content/value identity or binding;
- optional mapped key, with uniqueness validated within the recorded expansion membership when keying is declared;
- source ordinal only when a future explicit order-sensitive schema version deliberately makes order semantic; V1 ordinary population identity excludes incidental source ordinal, and workflows that require order can carry it in the mapped semantic item;
- the occurrence-to-current-Activation relation;
- current mapped Activations independently resolved by ordinary exact-reuse/substitution policy when their inputs are coherent, including partial fan-out reuse;
- a new expansion instance, new occurrence identities, and new mapped Activations on recurrence/revenance even if the same immutable collection value is consumed again;
- recursive causal ancestry for nested declared expansions without a nested-specific identity or scheduler model;
- a raw factual terminal-population representation over the exact authoritative membership, including members with and without `ActivationResolution`s;
- per-member terminal disposition and typed semantic terminal detail, resolved immutable outputs where available, exhaustive nullable declared-slot candidate-evidence references, and the mapped semantic item;
- input-conflicted members as terminal members with no Waking/`ActivationResolution`, with conflict-detail provenance reconstructable from authoritative records;
- zero-cardinality as a valid complete population;
- enough separation between full current-run provenance and ordinary semantic population data that incidental observation identity, source linkage, timestamps, and executor/scheduler facts do not contaminate reuse unless explicitly exposed as semantic input;
- a representation from which supplied population helpers can be reproduced by an ordinary Summon without hidden scheduler facts;
- explicit downstream reconciliation/aggregation/selection rather than implicit merging of divergent member state.

V1 Gather's primitive barrier closes when every authoritative member reaches a terminal disposition. Whether that completed population is acceptable for a particular continuation is ordinary downstream computation: all-resolved, minimum-resolved, partial-result consumption, quality gating, tournament selection, or richer logic is expressed through Gather projections and ordinary Summons rather than Gather policy.

Canonical encodings and digest domains follow the settled contract in requirement 6, and record/type names come from the canonical semantics documents (`ExpansionInstance`, `MappedOccurrence`, `ActivationResolution`, and companions) rather than being invented at persistence time.

### Terminal-disposition vocabulary and transition encoding

Terminal disposition is a **closed top-level enum with a typed detail layer**:

- The frozen top-level vocabulary is exactly the classes named by the canonical control semantics: `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, `skipped`.
- Every non-`resolved` disposition carries a structured detail record with a registered detail code and typed terminal-detail evidence where applicable. Process outcome, contract-validation facts, input-conflict summary/witness references, and structured abandonment/skip reasons belong to this detail layer. Declared-slot candidate evidence is a separate exhaustive semantic map and must not be redundantly copied into terminal detail merely because it informed classification.
- `input_conflicted` is explicitly pre-Waking: its durable detail references the authoritative input-conflict fact rather than a `WakingResult`.
- Detail codes are registered, not free text; the registry is versioned with the schema.

Transition encoding is **terminal-fact only**:

- A durable disposition/history record is the authoritative fact that a member reached a terminal class and may carry its timestamp per requirement 2. The corresponding semantic `GatherPopulation` member carries the terminal class and semantic typed detail but **not** the wall-clock observation timestamp; timestamps remain provenance unless a workflow explicitly projects them as experimental input.
- `pending` is the absence of a disposition record, never a disposition value.
- Intermediate lifecycle (staging, authorized/incomplete attempt, retryable terminal attempt) is represented by the ordinary Waking/`WakingResult`/Activation facts defined in requirement 10; there is no separate per-member or per-Waking state-machine transition log.

### Default semantic projection into the reuse envelope

Gather consumption follows a **projection-defined envelope** model:

- Each supplied Gather projection is its own canonical value (JCS-encoded under its own digest domain), reproducible from the semantic population by an ordinary Summon.
- The reuse envelope of a downstream consumer is defined by exactly the projection(s) it binds — no more, no less.
- The **default projection is minimal**: resolved member value bindings plus the mapped key when declared. Ordinals, per-member dispositions/details, cardinality, failure counts, candidate evidence, timestamps, and observation identities are not in the default projection.
- A workflow that consumes population facts beyond the default (counts, dispositions/details, mapped items, ordering, retained candidate evidence) must bind a projection that contains them — for example a population-stats or failure-evidence projection — and thereby correctly invalidates when those facts change. Consuming population facts out-of-band without binding them is a dataflow violation, not a reuse bug.

### Semantic population versus full provenance representation

The persisted representation is **a pure-content semantic value plus an authoritative manifest→population association**:

- A `GatherPopulation` semantic record is a canonical immutable value with content-derived identity under the gather-population digest domain. It carries the semantic population facts frozen in [`gather-population-record-encoding.md`](gather-population-record-encoding.md) and excludes authored expansion-site name, runtime observation identity (`ExpansionInstanceId`, `MappedOccurrenceId`, `ActivationId`, `WakingId`), wall-clock timestamp, executor identity, and scheduler-local facts. Content-identical populations from distinct sites or visits intentionally converge to the same population identity.
- A provenance manifest is an ordinary UUIDv7-identified observation. It records source/structural linkage to the authored expansion site, the `ExpansionInstance`, member occurrence identities, child Activations, relevant Wakings/`WakingResult`s where they exist, input-conflict facts where they exist, timing/origin/executor facts, and enough authoritative references to reconstruct the semantic population. The manifest authoritatively references the `GatherPopulation` content identity.
- The semantic payload reference is **one-way**: `manifest -> GatherPopulation`. `GatherPopulation` never embeds a provenance-manifest UUID. Reverse lookup from one population value to the zero-or-more manifests that observed it is a derived index/query, so later observations cannot perturb an already-converged semantic content identity.
- The manifest→population association records atomically after all referenced semantic content satisfies the local durability contract. If the same `GatherPopulation` already exists, a later observation reuses that semantic value and records a new manifest→population association rather than creating a distinct population merely to attach new provenance.
- Source linkage and observation identities are different roles. The authored expansion-site reference is structural/source provenance; `ExpansionInstanceId`, occurrence/Activation/Waking identities, and similar UUIDs are observation identities. Both remain outside semantic population content unless deliberately projected.
- A conformance fixture must demonstrate that the recorded `GatherPopulation` is exactly reproducible from the **provenance manifest plus the authoritative record closure it references**.

A future order-sensitive population mode is deliberately deferred; it is not a missing V1 schema decision.

## 16. Edge, output-policy, and fan-in records — activation model settled

Declared edges persist as one record kind: producer, consumer, and an optional value binding (producer output slot, consumer target path, access mode). No separate "order-only" edge class exists; edge class must not appear as a durable discriminator.

Edge activation is a producer-side declared output policy. The durable policy record maps the closed terminal-disposition classes, including `input_conflicted`, to activated outgoing edge sets, with a default of activate-all-on-`resolved`. The record shape must **reserve** deterministic predicates over a declared typed result envelope (evaluated only against recorded resolution values), without implementing a predicate language in V1.

V1 multi-predecessor fan-in is an AND-join. Each incoming binding preserves source resolution/evidence reference, target path/scope, access semantics, and exact immutable value. Input resolution applies the ordinary execution-view materialization algebra:

- disjoint projections coexist;
- overlapping projections coexist when every process-visible node in their intersection has the same kind and immutable content;
- same-value/same-target convergence is the trivial exact-overlap case;
- a broad tree and narrower projection may coexist when the narrower value is exactly the state already present at that relative path in the tree;
- contradictory content, kind, or presence/absence yields a typed pre-Waking input-resolution conflict.

A coherent overlap creates no new semantic value and is not a merge. A tree value bound at one target is not recursively unioned with a different tree value bound at that target merely because their internal changed paths happen to be disjoint. Divergent values remain separate unless the workflow binds them separately or an explicit merge/reconciliation Summon computes a new immutable value. No fan-in `join_mode` field is required.

When coherence succeeds, the ordinary durable `ResolvedInputSet` records the assembled bindings. When it fails, the Activation instead records a durable input-conflict fact and `input_conflicted` terminal disposition before any Waking exists. The conflict fact must preserve the participating sources/source classes, targets, access modes, exact immutable values, and a deterministic overlap witness. It must be sufficient to explain the conflict without pretending a valid `ResolvedInputSet` existed.

An `input_conflicted` policy may activate ordinary recovery control. Because the conflicted Activation has no `ActivationResolution` or triggering Waking, an edge routed on `input_conflicted` cannot obtain a `from` or `evidence-from` value from that producer; a recovery node binds the divergent operands explicitly from their original producers. The static graph validator should reject producer/disposition/value-source combinations that are guaranteed to be unsatisfiable.

## 17. RitualRevision records — historical identity and CAS body identity settled

A `RitualRevision` is an independently created durable historical authoring observation with its own opaque UUIDv7 `RitualRevisionId`. The **historical observation identity is not content-addressed**: two independently created observations may remain distinct even when their canonical record bodies or referenced Ritual content are equal.

The canonical immutable RitualRevision record body **is** ordinary CAS content addressed by `ContentDigest`. Authoritative history is established by RecordRegistry admission:

```text
RitualRevisionId -> ContentDigest<canonical-RitualRevision-record-body>
```

Copied observations retain their `RitualRevisionId` and reconverge idempotently. The same observation identity naming a different canonical record-body digest is an integrity failure.

The accepted logical shape is defined in [`history-authority-record-shape-sketch.md`](history-authority-record-shape-sketch.md). It includes, at minimum:

- exactly one `GrimoireId`;
- intrinsic ancestry `Root | Parents([RitualRevisionId, ...]) | Unresolved`;
- the exact authored document snapshot digest (`definition-text` domain);
- the normalized Ritual digest and optional normalized fault-overlay/run-metadata digests;
- normalization schema/version information;
- common `AuthorityContext`;
- authorship/source evidence where actually known.

RitualRevision parent ancestry is strictly intra-Grimoire. `Unresolved` contains no partial parent set. Later ancestry placement is additive through `TetherResolution` rather than by rewriting the revision. Root authority lives only on the Root RitualRevision, and ordinary Grimoire creation atomically Records the Grimoire plus its initial Root revision.

Cross-Grimoire derivation is represented separately by `GrimoireDerivation`, never by RitualRevision parentage. Bloodline advancement is also separate authority: recording a RitualRevision does not implicitly advance a Bloodline.

The document snapshot and per-domain normalized identities remain distinct identity roles: the snapshot preserves exact authored bytes, while each normalized digest represents semantic content for its domain. Exact-content equality may therefore support correspondence queries but **must not** establish causal origin, authorship, transport provenance, ancestry, or Bloodline selection.

The Preserve-before-Record ordering applies to the canonical record body and every newly referenced immutable CAS value. The stronger local durability and atomicity requirements are frozen in [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md).

---

# Important questions that are not schema blockers

The following remain intentionally open without preventing implementation of the skeleton:

- exact Ritual TOML/DSL syntax;
- exact CLI spelling for Capture, Promotion/Advance, Publish, Interment/Resurrection, merge, force, history authoring, or inspection;
- exact naming rules for named project-state lineages;
- exact user-facing terms/rendering for extinct/fossil clades;
- exact CLI selectors/options for Embalm/Exhume;
- exact retention-policy language and storage-provider configuration;
- exact mapped-expansion/gather surface syntax;
- exact physical table/record decomposition and canonical encoding of the frozen input-conflict facts;
- physical RecordRegistry database layout and secondary indexes;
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
- future clean/prune behavior for destination-only files;
- shared-machine service/database/synchronization details.

A top-level project UUID is also not assumed necessary. Shared immutable ancestry may be sufficient until concrete policy/trust/grafting requirements show otherwise.

---

# Readiness criterion

GIWRI is ready to implement the local skeleton now. Architecture freeze and concrete-backend conformance are separate gates: the semantic boundaries above may be frozen while the first implementation still has to prove that it satisfies them.

The first durable implementation should be treated as proven only when conformance fixtures demonstrate at least that:

1. independent replicas create new UUIDv7-identified history without identity collision;
2. copied UUIDv7-identified observations reconverge idempotently while equal canonical immutable values converge by their versioned content identities;
3. canonical authority-record bodies live in the same logical CAS as other immutable content, while RecordRegistry admission remains distinct from CAS presence;
4. duration measurement survives wall-clock adjustment;
5. actor, executor, invocation, and environment dimensions remain distinguishable;
6. arbitrary recorded states exist without being assigned generic live/interred state;
7. Promotion explicitly selects a state into a named lineage without deleting siblings;
8. concurrent Promotions preserve divergent lineage heads;
9. nearest named anchor ancestry remains reconstructable for unnamed failed/parallel descendants;
10. concurrent Interment and Promotion create explicit lifecycle ambiguity rather than last-writer-wins;
11. Interment cannot erase project-state ancestry or cancel independent retention obligations;
12. old versioned identities remain interpretable/verifiable;
13. arbitrary project/source states branch/merge without depending on external Git history;
14. every Activation's exact immutable input routing is reconstructable, including either its coherent `ResolvedInputSet` or the exact conflict evidence that terminalized it as `input_conflicted`;
15. retry cannot silently consume a newly recorded branch state and an input-conflicted Activation cannot be mistaken for retryable physical execution;
16. exact substitution remains distinct from content deduplication and produces a current ActivationResolution;
17. Capture can record external/manual state without a GraphInstance;
18. Promotion and Publish remain separate authoritative events;
19. merge Publish preserves/captures the destination and records the merge result before external mutation;
20. force Publish cannot make GIWRI-displaced state unrecoverable;
21. an ambiguous Waking follows the effective `ambiguous_retry` contract, including safe-by-default private execution and unsafe-by-default external-effect authority, without inventing a generic per-operation idempotency model;
22. the local object/materialization interfaces do not require logical content to be permanently tied to one physical store/path;
23. workflow Wakings cannot obtain selection/lifecycle/storage-admin authority by invoking GIWRI from inside the sandbox;
24. mapped expansion/collection/gather conformance covers duplicate content, unique keyed selection and reorder, recurrence through an expansion site, retry inside a map, partial per-member reuse, zero-cardinality, interruption around membership Record, terminal members without values including `input_conflicted` members, reproduction of population helpers from projected semantic facts, nested declared expansion using the same generic machinery, convergence of content-identical populations observed at distinct sites/visits, one-way manifest→population association with derived reverse lookup, byte-identical population reconstruction from manifest plus referenced authoritative record closure, and exclusion of timestamps/runtime observation IDs from ordinary population identity;
25. crash injection across input-conflict Record, Waking authorization, process execution, content Preserve, result Record, Activation terminal Record, and downstream eligibility reconstructs only states justified by recorded facts, never infers success from stray CAS bytes, and never blindly retries a potentially effectful incomplete Waking;
26. every newly authoritative record references only CAS values whose required Preserve durability boundary was already satisfied;
27. explicitly atomic RecordRegistry record groups recover all-or-nothing, including Grimoire plus initial Root and the terminal record groups required by execution semantics;
28. multi-predecessor fan-in accepts coherent overlapping projections, terminalizes contradictory projections as `input_conflicted` before Waking, and never turns divergent tree values into a recursively merged tree without explicit workflow computation;
29. an `input_conflicted` recovery path can route control without inventing an output/evidence value from the conflicted Activation, while the original divergent operands remain explicitly bindable from their actual producers.

Remote/tiered-storage conformance can arrive later, but before that feature ships it must additionally prove the cases in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md). Shared-machine mode likewise remains deferred until the portable/local substrate is conforming.

The goal is not to design every future feature before writing code. It is to make sure the first bones are shaped so later systems do not have to break them to learn from the dead.