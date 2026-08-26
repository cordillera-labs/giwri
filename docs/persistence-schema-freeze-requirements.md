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

---

# Requirements to settle before durable schema freeze

## 1. Merge-safe identities below `GraphInstanceId` — identity construction settled

The identity construction rule is now frozen and uniform:

> **Every independently created durable historical fact receives its own opaque UUIDv7. Every canonical immutable semantic value receives a versioned content-derived identity. Relationships are explicit records; child identities are not derived from parent identities.**

This applies to Activations, Wakings, `ExecutionContinuation`s, Capture observations, Promotion/Advance and Interment/Resurrection events, Publish/effect attempts, runtime expansion instances, mapped occurrences, and other independently created typed durable observations.

UUID ordering is useful for indexing/locality only. It is not authoritative causal order, scheduler order, recurrence order, fan-out order, or lineage position. Machine-local row numbers, insertion order, scheduler sequence, PIDs, or parent-local counters cannot replace the durable UUID.

Copied observations retain identity and reconverge idempotently. Independently created observations receive distinct UUIDv7s even when their semantic fields match. Parent/child and other structural relationships are represented by explicit references.

Concrete record layouts still need to carry these IDs, but merge-safe identity **construction itself is no longer a schema blocker**.

## 2. Wall-clock chronology and monotonic duration are distinct

Durable timing must preserve UTC wall-clock timestamps for chronology/correlation and monotonic elapsed measurements or recorded durations for queue/execution/record/effect intervals, with enough clock source/epoch metadata to avoid invalid comparisons.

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

## 6. Canonical encoding and digest identity — encoding contract settled

The identity class was already settled: canonical immutable semantic values use deterministic content-derived identities, and equal canonical content intentionally converges to one semantic identity.

The durable encoding contract is now also settled:

- **BLAKE3 is the content digest algorithm**, applied under per-identity-class domain separation using key-derivation context strings (for example `giwri:v1:file-content`, `giwri:v1:tree`, `giwri:v1:normalized-definition`). The canonicalization/semantic-schema version is part of the domain context or the digested bytes, never carried only alongside the digest.
- `ContentDigest` is persisted as an explicit versioned structure — domain, algorithm/version, digest bytes — with a canonical string rendering of the form `<domain>:<algo>:<hex>`. GIWRI does not adopt an external multiformat encoding.
- **Raw byte content digests as raw bytes with no canonicalization.** This covers file payloads and the exact authored definition text: byte-identical content has identical identity.
- **Structured canonical semantic values encode with RFC 8785 canonical JSON (JCS) before digesting.** This covers normalized definition revisions, preserved collection values, and other canonical records. Non-finite floats are rejected at validation before a value can become canonical.
- **Immutable directory/state trees use a minimal versioned Merkle tree record**: entries sorted bytewise by name, each carrying the name, a small closed entry kind, and the child `ContentDigest`, canonically encoded and digested under the tree domain.
- **TOML remains the human authoring surface only.** An authored definition's exact **document snapshot** identity digests the root document's raw bytes under the `definition-text` domain; normalization parses each semantic domain of the authored text (Ritual, fault overlay, run metadata) into its own canonical semantic value whose identity follows the JCS rule under that domain's digest context. A change confined to one domain changes the document snapshot but not another domain's normalized identity. The execution kernel consumes canonical values and digests and never depends on the authoring format. (See requirement 17 for the definition-revision record that ties these identities together.)

A digest match for the same canonical value is ordinary convergence/deduplication. A digest collision between different canonical values is an integrity failure and must never silently collapse them. For historical observation families, a content match never substitutes for an observation identity or provenance relation: independently created observations remain distinct even when every referenced content digest is equal.

JCS conformance and the canonical tree encoding must be pinned by fixtures — including published RFC 8785 test vectors — rather than by whichever serializer behavior the first implementation happens to exhibit. What remains open here is only physical representation migration mechanics, which must preserve semantic identity.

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

For every Activation whose input assembly conflicts, the schema must instead reconstruct the exact incoming immutable facts that were considered: source references and source classes, target paths/scopes, binding/access modes, conflict location/kind, and the resulting `input_conflicted` terminal disposition.

The schema must not rely on the mutable execution filesystem after the fact.

## 10. Waking, result, terminal disposition, and crash windows

A Waking is one physical execution attempt and receives a UUIDv7 `WakingId` immediately before user code may be spawned.

The durable record families must preserve at least:

- `WakingId`, parent Activation, attempt/retry/revenance relation, executor identity, resolved immutable input set, effective resources/capabilities/effect authority, start chronology, and any treatment/fault context;
- `WakingResult`, keyed by `WakingId`, carrying process outcome, validation/contract classification, retained failure evidence, harvested output references, timings, and enough data to decide retry versus final Activation fate;
- `ActivationResolution`, where applicable, naming the terminal Waking and final exposed output map;
- terminal disposition/detail for all six closed classes;
- pre-Waking input-conflict fact for `input_conflicted`, with no Waking/WakingResult/ActivationResolution;
- one local atomic authority transaction when a terminal Waking produces both its `WakingResult` and the Activation's final semantic resolution/disposition;
- reconstructable ambiguity when Waking authority exists without a `WakingResult` because execution may have happened before a crash.

The schema and implementation need crash-injection tests around at least:

1. before Waking authority;
2. after Waking authority and before spawn;
3. after spawn and before result;
4. after result/output preservation but before terminal transaction;
5. after terminal authority but before downstream planning;
6. during Capture/Publish boundary operations.

## 11. Capture observations

A Capture record is a UUIDv7 observation of mutable external state becoming an immutable value.

It must preserve source boundary identity/location where appropriate, exact captured immutable value/content identity, actor/origin/provenance, chronology, warnings/ambiguity evidence needed to explain what was not captured, and the authoring/configuration identity governing the Capture policy.

Capture records may exist outside any Ritual graph instance.

## 12. Publish/effect records

Publish and other explicit external effects need durable attempt/result records separate from ordinary immutable output identity.

The schema must preserve exact immutable source state/value, destination authority/boundary, observed destination pre-state or expected preimage when used, reconciliation mode/policy, displaced-state preservation where required, attempt/result chronology, actor/executor identity, and ambiguous outcome state after crash.

A successful Publish does not imply Promotion, and a Promotion does not imply Publish.

## 13. External ambiguity is evidence

Dynamic external state and validation ambiguity must not collapse into hidden booleans or prose-only logs.

Where an external input cannot be captured reproducibly, a validator cannot establish a required property, or an effect outcome is ambiguous, persist the ambiguity as typed evidence attached to the relevant observation/result.

## 14. Reserve abstraction boundaries for Archive/Hydrate and placement

Even if the first local store keeps every object on one disk, the implementation should already route physical object access through a storage abstraction capable of later representing multiple locations/tiers, placement verification, Archive/Hydrate, Evict/Reclaim, and degraded or unavailable payload states.

The V1 local backend may implement only resident local storage plus no-op policy decisions. The API boundary should not require schema-breaking changes when remote/archive backends arrive.

## 15. GatherPopulation and manifest exact encoding — accepted freeze

The V1 GatherPopulation encoding is accepted in [`gather-population-record-encoding.md`](gather-population-record-encoding.md). The population is a canonical semantic value under the `giwri:v1:gather-population` digest domain, with one root object `{member: [...], schema: 1}`; each member carries exactly the six always-present fields `disposition`, `disposition_detail`, `evidence`, `item`, `key`, and `resolution`; the member array is sorted by whole-member canonical JCS bytes; `key` is string-or-null; `item` is inline canonical JSON; there is no ordinal or derivable aggregate; and the population has no hidden expansion-site identity.

The provenance manifest remains a separate UUIDv7 historical observation that references the population and the authoritative record closure from which it is reproducible. The manifest's exact durable record shape remains part of execution-schema work, but the population encoding itself is no longer open.

An order-sensitive population contract remains an intentionally deferred possible V2 extension only if a concrete workflow requires one; it is not a V1 schema blocker.

## 16. Edge/output/fan-in representation

The durable model must preserve enough authored/elaborated structure and runtime resolution evidence to reconstruct:

- declared producer→consumer edges and optional bindings;
- producer-side output policy by terminal disposition;
- resolved output slots and immutable values;
- AND-join predecessor satisfaction;
- compatible repeated assertions of the same immutable execution-view state;
- contradictory overlap that produced pre-Waking `input_conflicted`;
- exact mapped occurrence and expansion-instance identity where an edge participates in expansion;
- prior-evidence bindings without conflating them with ordinary immutable inputs.

No record family may imply recursive merging of divergent immutable values merely because several predecessors target related paths.

## 17. Workflow-definition revision records

A workflow-definition revision is an independently created durable historical observation, identified by UUIDv7 rather than by content digest.

The durable model must preserve at least:

- observation identity;
- enduring workflow-history identity;
- exact authored document snapshot/content identity;
- normalized Ritual content identity;
- optional normalized fault-overlay and run-metadata identities;
- parent revision observation identities where authoritative;
- an explicit distinction between affirmative root ancestry and unresolved ancestry placement;
- source/origin/provenance metadata where known;
- actor/origin and wall-clock chronology under requirements 2–3;
- enough schema/compiler identity to interpret the normalized values later.

Exact-content equality may be indexed to propose or report correspondence among revisions, but it **must not** select an origin revision or establish provenance. A copied authoritative revision record reconverges by its observation identity; a bare definition with the same bytes is not thereby the same historical observation.

The accepted Grimoire/Bloodline/Scion model further requires the eventual durable history schema to separate:

- `GrimoireId` from `RitualRevisionId` and `BloodlineId`;
- immutable RitualRevision recording from immutable Bloodline advancement/selection events;
- RitualRevision ancestry from Bloodline selection ancestry;
- strict intra-Grimoire RitualRevision parentage;
- tethered root-connected ancestry from unresolved untethered components;
- additive later tether-resolution authority from the immutable RitualRevision observation being attached;
- resolved single-Scion frontiers from rival-Scion divergent frontiers;
- explicit full-frontier reconciliation from ordinary ancestry-monotonic advancement.

The current M1 `WorkflowLineageId`, `DefinitionRevision`, `DefinitionRevisionId`, `RegisteredRitual.head`, and `BindingStatus` representation remains transitional and must migrate before those names or shapes are treated as a frozen long-lived schema.

---

## Freeze exit criteria

Before declaring the first durable schema frozen:

1. every record family above has a written canonical shape or an explicit abstraction boundary proving it can be added without reinterpreting existing records;
2. observation IDs and content IDs are used only for their intended identity classes;
3. actor/origin, chronology, and executor identity are not conflated;
4. logical history, preservation obligation, residency policy, and physical placement remain separable;
5. crash-injection tests exercise every authority boundary that could otherwise turn a partial write into false history;
6. replication tests show independently created observations remain distinct, copied observations reconverge by identity, and content equality alone never manufactures provenance;
7. canonical-encoding fixtures pin every content-derived identity class used by the schema;
8. old records remain interpretable under later physical storage migration or graceful version refusal.
