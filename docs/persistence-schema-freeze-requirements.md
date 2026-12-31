# Persistence schema-freeze requirements

GIWRI's architecture is specific enough to implement the execution skeleton, history model, logical CAS, RecordRegistry, immutable dataflow model, mutable/immutable filesystem boundary, project-state ancestry/selection model, and local lifecycle/storage administration. The remaining risk is no longer free-form architectural incoherence; it is omitting durable record shapes, violating accepted boundaries during implementation, or failing conformance obligations that would later be expensive to retrofit.

This document is a **schema-freeze checklist**, not a new subsystem proposal. **2026-11-12 amendment:** [conditional outcome sets and causal eligibility](conditional-outcomes-and-causal-eligibility.md) supersedes single-outcome and producer-routed control assumptions for the 0.6 schema. Durable proof encoding, outcome-selector behavior, mixed dynamic joins, and crash/lineage cases are **not yet frozen**. **2026-11-27:** the producer-routed (0.5.1) control model and its record families — `RouteDecision`, `EdgeObligation`, `JoinDecision`, the producer-routed `TerminalOccurrence` causes, and the 0.5.1 normalized-Ritual, elaborated-graph and static-plan records — have been removed from the codebase, with **no legacy-read support**: nothing decodes, recovers, reports or explains a 0.5.1 history. The consumer-declared families that replace them are listed in §16A. The history/persistence questions settled during PR #16 are now frozen by the accepted history, RecordRegistry, and crash-durability documents; broader project-state and execution record requirements below remain implementation-facing obligations where their narrower normative documents do not already freeze the exact answer.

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
- the generic Activation terminal-disposition vocabulary is `resolved` / `execution_failed` / `contract_failed` / `publish_ambiguous` / `publish_conflict` / `abandoned`, plus `cancelled` for a member a fail-fast group stopped, with a registered typed detail layer; `skipped` remains only a reserved spelling (no outcome may use it) and a member of the retired GatherPopulation schema-1 vocabulary — no admission path produces a `skipped` Activation or an `upstream_not_activated` detail, and a never-admitted Summon simply has no Activation; `publish_ambiguous` is legal only for a Publish boundary Activation whose destination may have been partially mutated without a complete confirmed outcome; `pending` is the absence of a disposition record and intermediate Waking lifecycle is inferred from ordinary Waking/`WakingResult` facts rather than a separate transition log;
- **the independent `GatherPopulation` schema-2 encoding carries exactly its own five-member disposition vocabulary (§15) and does not acquire `publish_ambiguous` by implication; boundary-Summon expansion-template eligibility must be settled before that content-identity encoding can change;**
- gather reuse envelopes are projection-defined, with a minimal default projection of resolved member values plus declared mapped keys;
- gather persists a semantic `GatherPopulation` canonical value and a UUIDv7-identified provenance manifest as one authoritative manifest→population association; the manifest references the population, and the population is byte-for-byte reproducible from the manifest plus the authoritative record closure it references;
- **immutable state is shared; mutable execution state is private; external authority is explicit; filesystem mutation crosses through Capture/Publish rather than Waking bindings;**
- `ContentDigest` semantic identity is separate from `StorageObjectId` physical representation;
- GIWRI has one logical CAS for immutable content, including canonical authority-record bodies; physical object storage, RecordRegistry authority admission, and process materialization are separate roles;
- `RecordRegistry` establishes authoritative `RecordId -> ContentDigest<canonical-record-body>` admission and is not a second canonical byte store;
- directory binding scope recurses by definition; `edit`, `create`, and `scratch` have distinct origin/lifecycle semantics;
- **data flows through the graph by immutable value reference, never by mutable pathname or “latest result”;**
- before reuse planning/execution, every causally reached command Activation obtains a reconstructable immutable resolved input set;
- the immutable input projections of one Summon have disjoint targets: validation refuses identical or nested input targets (`overlapping_input_targets`, amended 2026-11-27), so no input set can contradict and none is merged;
- retries preserve the resolved input set; revenant Activations resolve inputs anew;
- `WakingResult` and `ActivationResolution` are separate semantic roles;
- launch state has four distinct durable interpretations: pre-Waking refusal/staging (no Waking), authorized known-never-launched (Waking + `WakingResult.never_launched`), authorized with no `WakingResult` (potentially executed/ambiguous), and authorized with a terminal `WakingResult`;
- a Waking becomes authoritative immediately before user code may be spawned; no separate durable launch-authorization event is required;
- a recorded Waking without a `WakingResult` is potentially executed and must never be treated as definitely never-started;
- `WakingResult` is the terminal physical-attempt fact and absorbs process outcome, validation, classification, retained evidence, and harvested output references needed for ordinary recovery;
- referenced immutable content becomes durable before authoritative records are allowed to reference it; unreachable objects left by interrupted insertion do not imply recorded semantic results;
- when one terminal Waking determines the final semantic fate of a command Activation, the `WakingResult` and corresponding `ActivationResolution` or terminal disposition record atomically in one local RecordRegistry transaction; retryable results may leave the Activation unresolved;
- **Capture and Publish boundary Activations create no Waking; their authoritative Capture/Publish record and corresponding Activation resolution/disposition must retain the same preserve-before-record and atomic semantic-fate properties appropriate to the operation;**
- **[Added 2026-09-05]** a `StdioFragment` is diagnostic annotation of one Waking whose outcome could not be observed, and it is deliberately **outside** the terminal-fate atomicity group above: there is no terminal fate to be atomic with, and requiring atomicity with a group that does not exist would mean either inventing a terminal fact or dropping the diagnosis. It carries a `RecordId` of its own family that **references** the `WakingId` and never reuses it — one identity naming two bodies is the same-identity/different-body integrity failure this document forbids elsewhere, and a diagnostic record is not an exception to it. Its own write failing is logged and never escalated, because a Waking that could not be diagnosed is not thereby a Waking that reached a different outcome. The `WakingResult` likewise widens additively with per-stream capture facts, and the `EnvelopeSummary` with the process-visible captured/uncaptured fact of each stream. **[Revised 2026-09-06]** Each stream's *effective ceiling* was recorded beside that fact between 2026-09-05 and 2026-09-06 and is no longer: it is one dimension of the `EffectiveResourceCeilings` the envelope now carries whole, under the single member `ceilings`, so no ceiling is stated in two places and two conforming encoders of one contract cannot disagree. That absorption is not additive — `ceiling_ms` and the per-stream `limit_bytes` left the layout — so `WAKING_RECORD_SCHEMA` advanced from 4 to 5 and a pre-bump body is refused rather than migrated. `REUSE_KEY_LAYOUT` advanced from 1 to 2 in the same change, because the key digests the envelope wholesale and a build computing layout-1 keys over a widened envelope would substitute across contracts it never compared. Both are permissible only because this work precedes freeze, which is why the ceilings plan is freeze-blocking by construction;
- **[Added 2026-09-05]** a `ReuseDecision` is what exact-reuse planning decided for one Activation, minted only where no other family can state the answer: every substitution — which records no Waking at all — and every `exact` miss, whose Waking records *that* planning missed and has nowhere to record which eligibility test refused. A Summon declaring `reuse = "never"` mints none, because the resolved keyword plus the absence of a decision is the whole explanation and a second record for a question the definition already answers is exactly what the launch-authorization boundary refuses. It carries a `RecordId` of its own family that **references** the `ActivationId` and never reuses it, on the same identity law the `StdioFragment` answers to. It belongs to **two** atomicity groups, one per outcome, and never records alone: a **miss** is admitted in the same transaction as the `Waking` it explains, because a miss is only true of the attempt it authorized; a **hit** is admitted in the same transaction as the `ActivationResolution` it produced. Consequently an `exact` miss whose subsequent staging fails records nothing, because no Waking is minted;
- **[Added 2026-09-05]** the `Waking` body widens additively with the declared reuse `policy` — read back by source eligibility rather than re-derived from a definition that may since have been revised — and with the exact-reuse `key` its execution contract derives, recorded on every attempt whose realization identity is strong, whatever the declared policy, so a Summon later switched to `exact` is answerable from facts. `Waking.reuse` remains the *outcome* and is always a miss: a hit produces no Waking, and the decoder refuses the `hit` spelling on this family by name;
- **[Added 2026-09-05]** `ActivationResolution.basis` widens from an attempt identity to `waking | substitution`, discriminable by spelling — a `WakingId` is a bare UUID and a `RecordId` is `kind:uuid` — so a body written before the widening decodes as an attempt basis with no migration. A substitution basis naming a record of any family other than `ActivationResolution` is refused;
- **[Added 2026-12-29]** the `WakingResult` body widens additively with an optional `unpublished_caches`: one `{cache, detail, reason}` per reusable cache the attempt bound and did not publish, `reason` being `fallback`, `discarded` or `miss`. It is absent when there is none, so every earlier body decodes unchanged and an attempt without one keeps its bytes. It states how the attempt ran, never a cache's contents or generation, and no classification, reuse key, or recovery reads it;
- **[Added 2026-09-05]** substitution and prior-evidence binding never meet, and the law is stated rather than expressed as a member: `evidence-from` is statically valid only on the `execution_failed`/`contract_failed` branches while a substitution source must have *resolved*, so a substituted Activation can never be the producer of an `evidence-from` edge, and a substituted consumer resolves its inputs before reuse planning. No `via_substitution` member is minted;
- crash consistency is local ordering, while independently resumed sibling continuations are preserved and reconciled later rather than prevented with distributed locking;
- `ambiguous_retry` governs only a recorded Waking with no authoritative `WakingResult`; known Waking outcomes continue to use ordinary retry policy;
- `ambiguous_retry` is a closed command-Summon-level `safe` / `unsafe` policy, defaulting to `safe` when no Waking external-effect authority is granted and `unsafe` when any is granted; today that authority is the effect-capable capability set of the resolved Runtime, with future typed effect interfaces joining the same set; an explicit declaration overrides the default;
- `publish_ambiguous` is a separate Publish-transition outcome and never participates in Waking `ambiguous_retry`;
- GIWRI records what external authority arbitrary shell code was granted but does not infer a closed external-operation taxonomy or per-operation idempotency from process internals;
- exact substitution, physical content deduplication, and prior-evidence visibility are separate concepts;
- divergent branch state never merges implicitly;
- a Summon records facts and never names its consumers: each consumer declares its inputs and admission condition, and the scheduler admits from authoritative recorded facts (consumer-declared admission);
- **requests for additional authority, budget, review, clarification, or other judgment are ordinary typed result values — artifacts and outcome labels that consumers declare conditions on — and, where human judgment is required, a Vigil; there is no generic escalation operation, `EscalationId`, or escalation-specific durable record family, and a Vigil may select only among declared continuations rather than mutate an already-authorized Waking envelope;**
- multi-predecessor fan-in is a conjunction of the consumer's declared required inputs; compatible overlapping immutable projections may assert the same execution-view state, but fan-in never recursively merges divergent immutable tree values;
- **Preserve** makes immutable semantic values durably available under their content identities;
- **observation is not authority:** observed or preserved bytes acquire historical/semantic standing only through the authoritative record family that owns that meaning; CAS/capture/telemetry presence alone cannot imply success, output resolution, resource-limit cause, or external-effect outcome;
- **Record** establishes authoritative immutable historical facts/references;
- **Capture** imports mutable filesystem state by preserving its content and recording the observation; GraphInstance admission performs exactly one project Capture under the project `[capture]` grant before entry Activations become eligible and pins it as `project.capture`; explicit Capture boundary Summons may make later observations but only by refining that grant; standalone Capture also exists outside Ritual execution;
- **Promotion / Advance** explicitly selects an immutable project state as the next accepted anchor of a named maintained project-state lineage;
- historical existence is not lineage membership; successful execution is not Promotion;
- most recorded experimental states may remain unnamed forever while retaining ancestry to their nearest promoted anchor(s);
- named project-state lineages are represented by immutable selection/lifecycle history, not one last-writer-wins mutable head pointer;
- concurrent Promotions preserve divergent lineage heads until explicit reconciliation;
- **Publish** applies selected immutable state to an external mutable filesystem as an engine-side external transition; it is not Waking effect authority. The initial boundary-Summon surface is safe/create-only, has no value slots, settles to a disposition consumers may declare conditions on, and uses `publish_ambiguous` when complete destination state cannot be established after mutation may have begun. Promotion does not imply Publish and Publish does not imply Promotion;
- merge Publish captures the current destination **as an internal preservation step of the Publish transition**, computes/records a merge result, and only then mutates the destination;
- force Publish likewise owns its preservation Capture internally: it bypasses reconciliation but not preservation, and GIWRI-controlled displaced state must become recoverable immutable content before being made unreachable;
- safe/create-only Publish does not perform a ceremonial destination pre-Capture because it never overwrites or deletes existing state; a collision established before mutation is `execution_failed` and leaves that destination unchanged;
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
- each mapped occurrence creates an ordinary current Activation whose retry/revenance/reuse behavior follows the ordinary Activation/Waking model when the template is a command Summon, including partial fan-out exact substitution;
- nested declared expansion composes recursively through ordinary expansion and Activation machinery rather than introducing a nested-specific runtime model;
- V1 gather is a population barrier over authoritative membership and terminal member dispositions; terminality is factual while acceptability is ordinary workflow computation;
- built-in population conveniences must be reproducible from Gather-exposed semantic values by an ordinary Summon rather than depending on hidden scheduler meaning;
- gather never implicitly merges divergent immutable state; reconciliation, aggregation, or selection remains explicit computation.

Normative sources include:

- [`technical-spec.md`](technical-spec.md)
- [`control-execution-semantics.md`](control-execution-semantics.md)
- [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md)
- [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md)
- [`boundary-summon-semantics.md`](boundary-summon-semantics.md)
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

The project dimension this requirement reserved is now filled. `AuthorityContext` carries a **required** `project: ProjectId` — the durable identity a project declares in its own `giwri.toml`, minted by `giwri init` and preserved by every copy of the directory — so every authority-bearing observation says which project the authority was exercised for. One canonicalization (`giwri_domain::authority_envelope`) reaches all nine families that carry the envelope: the six history families, and Capture, Publish and boundary-failure in the engine.

**No version constant moved to make this a breaking change, and that is deliberate.** The envelope reader's accessors are required or optional by name, so a body written before this member fails to decode on the member's own absence, naming it. Reaching for `CANONICAL_RECORD_SCHEMA` instead would have been wrong twice over. It is not only a record-layout marker: `document_normalization.rs`'s `schema_marker()` puts it inside the normalized-definition, normalized-run-metadata, normalized-fault-overlay and elaborated-graph records, which are *content identities*, so bumping it to announce a provenance change would have re-identified every `DocumentIdentity` in GIWRI. And it would not have cut cleanly: the Waking gates on its own `WAKING_RECORD_SCHEMA` and would have survived the bump while `WakingResult` did not, splitting an atomicity group. `CANONICAL_RECORD_SCHEMA` therefore stays at 1 and no content identity moves. The authored surface *is* versioned for this — `giwri_schema` `0.4.0`, project domain `0.2.0` — because `[project].id` is a required authored key, which is a breaking change to a closed surface whose acceptance is equality.

Two limits belong beside it. **Attribution is not authorization:** the identity is a claim in a file whoever holds the project may edit, which is fine for attribution and is never a basis for an access decision; enforcement, if ever wanted, belongs to whatever serves a shared store, treating the identity as a label it verifies rather than a credential it trusts. And **the execution families are not reached:** `Waking`, `WakingResult`, `ActivationResolution`, `ReuseDecision` and `TerminalDisposition` carry no provenance envelope and are not given one here. Recovering a run's project is therefore a join rather than a member read, and as of 2026-09-09 that join does not exist durably — there is no `GraphInstance` record body, no `GraphInstanceId` is minted in production, and the admission Capture records a `direct` cause indistinguishable from a hand-typed `giwri capture`. The `ExecutionContinuationId` correlates a run's boundary crossings and Wakings, and each boundary crossing is attributed, so a run that performed at least one boundary Capture or Publish is attributable through it; a run that performed none is not. Closing that gap is a durable run-identity edge, and a separate decision with its own cost.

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

**0.6 extension:** Every resolved command Activation may expose an unordered canonical **set of ritual-authored outcome labels** in addition to its one engine-defined disposition. New `ActivationResolution` encodings and exact-reuse witnesses must include/verifiably reconstruct that set, its pinned classification/selector contract, and required evidence. A reused result obtains a current-run resolution but must not change its classifications. `ActivationResolution` schema 4 carries the sorted (possibly empty) `outcomes` set with its exit selection evidence.

A conditional producer not selected in a visit has **no Activation** and no terminal record in that visit. The classifier's resolved fact plus the pinned Ritual and exact scope path establishes authoritative **negative eligibility**. When a consumer admits with a guarded source, its durable `AdmissionDecision` / `ResolvedInputSet` must include the exact classifier fact/lineage basis, the conditional predicate, the resulting selected/absent source identity, and any pinned `Absent` with a negative proof. Recovery must never replace that absence or a failed selected current producer with an older result; ordinary historical optional reads retain their separate bounded causal-latest meaning. The spike's `GuardProof` is a reference model representation **only**, not an approved persisted record member layout.

For every command Activation that resolves successfully, the schema must reconstruct the exact immutable semantic inputs, causal predecessor resolution/output slots, logical target/binding/access semantics, mapped/structured bindings, prior-evidence visibility, effective semantic execution envelope, whether resolution came from Waking(s) or substitution, final exposed outputs, and substitution source where applicable.

A retry points to the same immutable resolved input set as its Activation. A new/revenant Activation resolves inputs anew. There is no input-conflict record: validation refuses overlapping input targets, so input assembly never fails on its values (amended 2026-11-27).

Boundary Activations have their own simpler immutable/dataflow envelopes under [`boundary-summon-semantics.md`](boundary-summon-semantics.md): Capture records its effective authorized source/refinement and resulting immutable slot; Publish records its exact immutable source, destination, attempt/progress, and terminal outcome, with no Waking execution envelope.

## 10. Preservation, recording, and result lifecycle — crash behavior settled

The behavioral lifecycle is now frozen around a minimal ordinary-record model rather than a dedicated transition event stream.

> **Record authority before action; Preserve content before Record references.**

For command Activations, the first durable schema must preserve these boundaries:

- input assembly happens before reuse planning, over targets validation has proved disjoint;
- pre-launch reuse planning, immutable-input retrieval, sandbox preparation, and materialization of a coherent `ResolvedInputSet` may occur without creating a Waking historical fact;
- recording the Waking itself is the launch-authorization boundary, immediately before GIWRI may spawn user code, and the `exact` reuse miss that explains why this attempt exists is admitted in that same transaction rather than beside it;
- no user process is deliberately spawned before its Waking is durably authoritative;
- a recorded Waking without a `WakingResult` is potentially executed and therefore cannot be replayed as though it definitely never started;
- `WakingResult` is the terminal physical-attempt fact and carries or references process outcome, terminal classification, contract-validation result, retained evidence, timing/duration, and harvested output references as applicable;
- ordinary node failures record a `WakingResult` when the engine remains capable of recording authoritative history; inability of GIWRI itself to record one is engine crash/correctness failure rather than a workflow outcome class;
- all immutable content referenced by an authoritative result must satisfy the local durability contract before those records become authoritative;
- unreachable immutable objects left by interrupted insertion are non-authoritative and reclaimable;
- when a terminal Waking directly determines the final semantic fate of the Activation, its `WakingResult` and corresponding `ActivationResolution` or terminal disposition record atomically in one local RecordRegistry transaction;
- an Activation resolved by exact substitution records **no** Waking and no `WakingResult`: its `ReuseDecision` and its current-run `ActivationResolution` record atomically in one transaction, through an entry point that proves the group agrees and that every value the resolution exposes is present — checked through the same shared presence primitive the terminal path uses — before either identity is admitted. Residency is checked at lookup and not *held*, so a value reclaimed between the two is refused there, whole group or none of it, rather than producing a partial resolution;
- a retryable `WakingResult` may record while the Activation remains unresolved;
- an incomplete Waking follows the effective `ambiguous_retry` contract: private/no-effect execution defaults to replayable, while any declared Waking external-effect authority defaults to non-replayable unless the workflow author explicitly declares `safe`;
- lifecycle state is reconstructed from the existence/absence of `Waking`, `WakingResult`, `ActivationResolution`, and terminal-disposition facts rather than a separate queued/running/retrying transition log;
- independent sibling continuations are not prevented with distributed locking; their divergent observations remain valid history for later reconciliation.

For boundary operations:

- GraphInstance admission Capture must become authoritative before selected entry Activations become eligible; if it cannot be completed and recorded, graph execution does not begin;
- an explicit Capture Activation has no Waking and resolves only after its `CaptureRecord` and immutable output are durably authoritative;
- a Publish Activation has no Waking and resolves/disposes only with its authoritative `PublishAttempt` evidence;
- an established safe-Publish collision before mutation is `execution_failed`;
- if external mutation may have occurred but complete intended destination state cannot be established, the terminal disposition is `publish_ambiguous`, not a generic execution failure and not Waking `ambiguous_retry`;
- `publish_ambiguous` is terminal with no automatic replay or cleanup; any later diagnosis/Capture/human intervention is separately caused and recorded;
- future destructive Publish modes preserve and record displaced destination state internally before destructive mutation may begin.

The core inferred command states remain:

```text
Activation exists, no Waking, no terminal disposition
    -> no physical attempt is authorized yet

Waking exists, no WakingResult
    -> physical attempt may have executed; terminal outcome is incomplete/ambiguous

WakingResult exists, Activation unresolved
    -> one terminal attempt is known; another Waking may still be permitted

ActivationResolution exists
    -> Activation resolved for downstream semantic dataflow

terminal disposition exists without ActivationResolution
    -> Activation terminal without a semantic result value
```

Boundary Activations use the same final two semantic roles but derive them from Capture/Publish records rather than Wakings.

The concrete database table/record decomposition may still choose to co-locate fields where convenient, but it must not introduce extra lifecycle semantics or require a fine-grained event log to recover these states.

Crash-injection conformance is part of durable implementation readiness: implementations must interrupt the engine around resolved-input Record, Waking Record, process spawn/execution, CAS insertion, `WakingResult` Record, Activation terminal Record, admission/explicit Capture, Publish mutation/progress recording, and downstream eligibility and prove no authoritative success is inferred from stray bytes or missing records, no user process is deliberately spawned without a durable Waking, referenced content precedes semantic authority, boundary mutation uncertainty becomes `publish_ambiguous`, and downstream work never consumes a partially Recorded result.

The complete local durability semantics are frozen in [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md).

## 11. Capture records

Capture is an observable mutable-to-immutable boundary operation that inherently preserves the observed content and records the Capture observation.

The persisted model must record captured immutable tree/content, portable external source/root/scope evidence, effective project-grant refinement where applicable, reason/origin where useful, actor/timestamp/executor evidence, causal role, project ancestry relationship, and distinct Capture observation identity even when several Captures point to identical content.

The scope evidence is the **authored grant plus its resolved project-reserved set**: the `include` and `exclude` entries as the author spelled them, and the `reserved` array — the fixed `giwri.toml` manifest. Bound Ritual documents are ordinary grant paths and are captured only when the effective grant includes them. The reserved set is recorded rather than re-derived because it is what makes the evidence portable: a reader re-derives the boundary the walk used from the record alone, and reproduces the captured tree byte-for-byte, without consulting a `giwri.toml` that may since have been edited or moved. Both members are present on every record written at `giwri_schema` `0.5.0` or later and absent on every record written before it, which is what lets a reader tell the two writers apart.

**This break is sequenced before the freeze, deliberately.** `0.5.0` is a breaking authored-surface change that also adds a required member to Capture evidence, and both land while the schema is still mutable. Freezing this family first and adding `reserved` afterwards would have needed either a migration for a frozen record family or a second member meaning "the set a reader must guess"; neither is an acceptable shape for evidence whose whole purpose is replay fidelity.

The same Capture record family may serve distinct causal roles without conflating them:

- **GraphInstance admission Capture** — exactly one per instance, completed before entry Activations become eligible and pinned as `project.capture`;
- **explicit Capture boundary Summon** — caused by its Activation, may occur at any causal point, and exposes one immutable file/tree slot;
- **internal preservation Capture for future destructive Publish** — causally associated with the `PublishAttempt`, preserves displaced destination state, and is not an authored graph node;
- **standalone Capture** — direct operation with no fake GraphInstance/Activation/Waking identity.

Equal observed content may converge by content identity while each Capture observation remains independently identified.

## 12. Publish and preservation-first transition records

Publish is an explicit immutable-to-external-mutable **engine-side transition**, not Waking effect authority.

The schema must represent, as applicable:

- immutable source state/value;
- external destination/scope and executor locality;
- semantic mode;
- expected/common base where required by merge mode;
- captured destination pre-state for modes that can displace existing state;
- merge result identity where applicable;
- independent `PublishAttempt` identity;
- the causing boundary Activation for graph-authored Publish;
- outcome including `resolved`, established `execution_failed`, or `publish_ambiguous`;
- established progress facts sufficient to explain an ambiguous partial Publish without pretending the complete destination is known;
- actor/origin/executor evidence;
- verification of managed destination projection where practical;
- linkage to preserved displaced state for destructive modes.

Safe/create-only Publish does not require destination pre-state Capture merely because Capture exists: it creates absent paths and refuses an established collision before overwriting/deleting existing state. Merge/force Publish, implemented as standalone CLI operations (`giwri publish --mode`), owns its preservation Capture internally; the graph author does not satisfy preservation-first by remembering to place a Capture predecessor.

Promotion/Advance identity is not a Publish record. A state may be Promoted without Publish or Published without Promotion.

## 13. Waking external-effect ambiguity and `ambiguous_retry` — behavior settled

GIWRI cannot guarantee generic exactly-once behavior for arbitrary shell code that has authority over external mutable reality.

The behavioral contract is deliberately small:

- a recorded Waking with no authoritative `WakingResult` is the ambiguous Waking state;
- known terminal `WakingResult`s use ordinary retry policy and are outside `ambiguous_retry`;
- `ambiguous_retry` is a closed command-Summon-level policy with exactly `safe` and `unsafe`;
- no Waking external-effect authority defaults the effective value to `safe`;
- any declared authority capable of changing external mutable reality defaults the effective value to `unsafe`;
- an explicit declaration overrides the default;
- `safe` means GIWRI may abandon/fence the incomplete Waking and create another Waking under ordinary recovery/retry limits;
- `unsafe` means GIWRI must not automatically replay the Summon merely by assuming that the prior process did not execute.

The first durable schema therefore needs to preserve or reconstruct the effective Waking external-effect authority and effective `ambiguous_retry` value that governed the Waking, plus enough provenance to explain a later automatic replay or refusal to replay. It does **not** require a generic external-operation identity, per-operation idempotency classification, deduplication-key model, or compensation protocol for arbitrary shell commands.

`publish_ambiguous` is intentionally outside this mechanism. It is a Publish boundary-Activation outcome with a `PublishAttempt`, not a missing `WakingResult`, and it is never converted into `ambiguous_retry` merely because both involve uncertainty.

GIWRI records what authority it granted; it does not pretend to know what arbitrary code did with that authority. See [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md) and [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

## 14. Archive/Hydrate abstraction must be reservable without making remote storage V1

Minimal V1 does not need remote storage, Embalm/Exhume, provider-aware retention, or promised payloads.

However, the first storage/persistence abstractions must leave room for Archive/ReplicationAttempt, HydrateAttempt, and Evict/ReclaimAttempt records carrying logical payload identity, physical stores/providers, policy evaluation, integrity verification, and outcome.

An Embalm operation must prove required qualifying remote copies before local eviction becomes legal. Failure/ambiguity leaves the local source payload intact.

## 15. Mapped expansion/gather record shape — V1 encoding settled

The fan-out control semantics and V1 `GatherPopulation` encoding are settled. [`gather-population-record-encoding.md`](gather-population-record-encoding.md) freezes the canonical member shape, terminal-disposition vocabulary, slot-map key sets, whole-member canonical ordering, digest domains, typed detail registry, and workspace encoder ownership.

**Boundary-Summon reconciliation:** `publish_ambiguous` widens the generic Activation disposition vocabulary but does not silently widen `GatherPopulation` schema 1. That independent canonical encoding still has exactly `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, and `skipped`. Before a Capture or Publish Summon may be used as an expansion template, architecture/implementation must either (a) prohibit boundary Summons as expansion templates and leave schema 1 unchanged, or (b) explicitly version/evolve the population encoding so the new terminal class can be represented. No seventh class may be smuggled into schema 1.

**Schema 2 (2026-12-28, owner decision).** Schema 1 was never implemented and is retired; its derivation context is burned. The live encoding is schema 2, which has exactly `resolved`, `execution_failed`, `contract_failed`, `abandoned`, and `cancelled`, and adds each member's outcome labels and the Gather's cohort result. Statements below about schema 1 are kept as history. [`mapped-expansion-runtime-semantics.md`](mapped-expansion-runtime-semantics.md) fixes the `ExpansionInstance`, `MappedOccurrence`, and `GatherResolution` records, and `GatherResolution` is the provenance manifest this section requires.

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
- current mapped command Activations independently resolved by ordinary exact-reuse/substitution policy when their inputs are coherent, including partial fan-out reuse;
- a new expansion instance, new occurrence identities, and new mapped Activations on recurrence/revenance even if the same immutable collection value is consumed again;
- recursive causal ancestry for nested declared expansions without a nested-specific identity or scheduler model;
- a raw factual terminal-population representation over the exact authoritative membership, including members with and without `ActivationResolution`s;
- per-member terminal disposition and typed semantic terminal detail, resolved immutable outputs where available, exhaustive nullable declared-slot candidate-evidence references, and the mapped semantic item;
- zero-cardinality as a valid complete population;
- enough separation between full current-run provenance and ordinary semantic population data that incidental observation identity, source linkage, timestamps, and executor/scheduler facts do not contaminate reuse unless explicitly exposed as semantic input;
- a representation from which supplied population helpers can be reproduced by an ordinary Summon without hidden scheduler facts;
- explicit downstream reconciliation/aggregation/selection rather than implicit merging of divergent member state.

V1 Gather's primitive barrier closes when every authoritative member reaches a terminal disposition representable under the population schema that governs that expansion. Whether that completed population is acceptable for a particular continuation is either a declared Gather count outcome (plan §4.7, §4.9; the schema-2 population carries its cohort result) or ordinary downstream computation: partial-result consumption, quality gating, tournament selection, or richer logic is expressed through Gather projections and ordinary Summons. [Mapped expansion runtime semantics](mapped-expansion-runtime-semantics.md) fixes the runtime records.

Canonical encodings and digest domains follow the settled contract in requirement 6, and record/type names come from the canonical semantics documents (`ExpansionInstance`, `MappedOccurrence`, `ActivationResolution`, and companions) rather than being invented at persistence time.

### Terminal-disposition vocabulary and transition encoding

For the retired **GatherPopulation schema 1**, terminal disposition is a closed top-level enum with a typed detail layer:

- The frozen population vocabulary is exactly `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, `skipped`.
- `publish_ambiguous` and `publish_conflict` are generic boundary-Activation dispositions but are **not representable in GatherPopulation schema 1**. That is a deliberate schema boundary, not an omission to patch locally.
- Every non-`resolved` population disposition carries a structured detail record with a registered detail code and typed terminal-detail evidence where applicable. Process outcome, contract-validation facts, and structured abandonment reasons (and schema 1's `skipped` detail code, which no current run produces) belong to this detail layer. Declared-slot candidate evidence is a separate exhaustive semantic map and must not be redundantly copied into terminal detail merely because it informed classification.
- **[Amended 2026-11-27]** schema 1 keeps the `input_conflicted` spelling and its detail code as frozen vocabulary, exactly as it keeps `skipped`: no admission path produces either, because validation refuses overlapping input targets and the input-conflict fact no longer exists.
- Detail codes are registered, not free text; the registry is versioned with the schema.
- ~~When semantic stdout/stderr capture lands, the registered detail layer must widen additively with `stdio_capture_limit_exceeded` under `execution_failed`.~~ **[Discharged 2026-09-05.]** It landed, and the widening was additive as required. `stdio_capture_limit_exceeded` is registered under `execution_failed` and means a stream required as a complete semantic capture exceeded its effective finite capture ceiling, so the Waking cannot resolve that stream as a semantic value. `capture_unenforceable` is registered beside it, also under `execution_failed`, and means the capture transport could not be established at all — a pre-launch refusal in which no payload process ran, which is why it is not `spawn_failed`, on `secret_unresolved`'s reasoning. Per-stream facts on the `WakingResult` identify each stream's mode, whether its capture was complete, whether it was truncated, how many bytes were retained, and the effective ceiling. A diagnostic-only truncation changes no terminal disposition and is deliberately encoded by neither code.
- Additional non-wall-clock resource ceilings likewise require typed terminal representation only where the backend can prove the ceiling caused termination. **[Settled 2026-09-06.]** The mechanism-truth spike ran and the answer is that no further detail code is registered: the two that exist are the engine's own bounded reader's, which is the only mechanism that knows why it stopped. A `RLIMIT_CPU` breach under the helper's soft-equals-hard spelling is an uncatchable `SIGKILL` indistinguishable from the supervisor's own timeout kill, and CPU is not an admitted dimension in any case; whether a writable-scratch breach is attributable is unmeasured, so a footprint breach keeps ordinary signal and exit classification. Registering a code for either is an additive layer change with a measurement behind it, and a test pins the absence so it cannot arrive by accident. Signal text and application stderr remain no substitute for any of it. **[Amended 2026-12-03]** The writable-scratch footprint now has that measurement and that mechanism: the surface is a disk directory, and the engine's own watchdog stops the Waking when it passes the bound, so `scratch_limit_exceeded` is registered under `execution_failed`, appended to the end of the registry as every widening of it has been. It means the engine stopped the payload because its scratch directory went past the footprint bound; the evidence is absent, as for the two capture codes. **[Amended 2026-12-25]** `scratch_unmeasurable` is registered after it, under `execution_failed` and with absent evidence: the same watchdog stopped the payload because part of the scratch stayed closed to it, so the bound could not be shown to hold. A `scratch_limit_exceeded` recorded before that date may mean either; no recorded body changes. The same change gives the `EffectiveResourceCeilings` enforcement-status vocabulary a third keyword, `monitored`, beside `enforced` and `not_established`, decoded the same way: the engine watched the dimension and would have stopped the payload over it, with a poll window a write can pass the bound inside. A monitored footprint states that window as `scratch_poll_ms` in the envelope's `ceilings`; the member is optional on the body, present exactly when the status is `monitored`, and refused when the two disagree. Neither widening moves `WAKING_RECORD_SCHEMA` or `CANONICAL_RECORD_SCHEMA`: a body written before them states `enforced` or `not_established` and no interval, which is what it means, so it decodes unchanged — unlike schema 4's `policy`, there is no fact the older body omits that a decoder would have to invent. `REUSE_KEY_LAYOUT` advanced to 5, because the key is a claim about the process-visible contract and `/tmp` changed filesystem.
- **[Added 2026-12-31]** The private `/dev/shm`'s three ceiling members (`shared_memory_bytes`, `shared_memory_entries`, `shared_memory_status`) moved no record schema. They are written together, and their joint absence has one meaning: the Waking ran before payloads had a `/dev/shm`. The effective configuration's `resource_defaults` gained the first two on the same terms, and a snapshot without them encodes back to its own bytes, so a run started by an earlier build still resumes; its remaining Wakings get this build's default, and each records it. No detail code was added, because the engine cannot prove this ceiling ended an attempt.

Transition encoding is **terminal-fact only**:

- A durable disposition/history record is the authoritative fact that a member reached a terminal class and may carry its timestamp per requirement 2. The corresponding semantic `GatherPopulation` member carries the terminal class and semantic typed detail but **not** the wall-clock observation timestamp; timestamps remain provenance unless a workflow explicitly projects them as experimental input.
- `pending` is the absence of a disposition record, never a disposition value.
- Intermediate lifecycle (staging, authorized/incomplete attempt, retryable terminal attempt) is represented by the ordinary Waking/`WakingResult`/Activation facts defined in requirement 10; there is no separate per-member or per-Waking state-machine transition log.

### Default semantic projection into the reuse envelope

Gather consumption follows a **projection-defined envelope** model:

- Each supplied Gather projection is its own canonical value, reproducible from the semantic population by an ordinary Summon.
- The reuse envelope of a downstream consumer is defined by exactly the projection(s) it binds — no more, no less.
- **[Amended 2026-12-28, owner decision]** The default projection is no longer minimal. `population` delivers every member's key, disposition, detail, and outcomes with its `member-slot` value, and the cohort result. It is an ordinary immutable `tree` value, so it needs no digest domain of its own. Ordinals, mapped items, candidate evidence, timestamps, and observation identities stay outside it.
- A workflow that consumes population facts beyond the default (mapped items, ordering, retained candidate evidence) must bind a projection that contains them and thereby correctly invalidates when those facts change. Consuming population facts out-of-band without binding them is a dataflow violation, not a reuse bug.

### Semantic population versus full provenance representation

The persisted representation is **a pure-content semantic value plus an authoritative manifest→population association**:

- A `GatherPopulation` semantic record is a canonical immutable value with content-derived identity under the gather-population digest domain. It carries the semantic population facts frozen in [`gather-population-record-encoding.md`](gather-population-record-encoding.md) and excludes authored expansion-site name, runtime observation identity (`ExpansionInstanceId`, `MappedOccurrenceId`, `ActivationId`, `WakingId`), wall-clock timestamp, executor identity, and scheduler-local facts. Content-identical populations from distinct sites or visits intentionally converge to the same population identity.
- A provenance manifest is an ordinary UUIDv7-identified observation. It records source/structural linkage to the authored expansion site, the `ExpansionInstance`, member occurrence identities, child Activations, relevant Wakings/`WakingResult`s where they exist, timing/origin/executor facts, and enough authoritative references to reconstruct the semantic population. The manifest authoritatively references the `GatherPopulation` content identity.
- The semantic payload reference is **one-way**: `manifest -> GatherPopulation`. `GatherPopulation` never embeds a provenance-manifest UUID. Reverse lookup from one population value to the zero-or-more manifests that observed it is a derived index/query, so later observations cannot perturb an already-converged semantic content identity.
- The manifest→population association records atomically after all referenced semantic content satisfies the local durability contract. If the same `GatherPopulation` already exists, a later observation reuses that semantic value and records a new manifest→population association rather than creating a distinct population merely to attach new provenance.
- Source linkage and observation identities are different roles. The authored expansion-site reference is structural/source provenance; `ExpansionInstanceId`, occurrence/Activation/Waking identities, and similar UUIDs are observation identities. Both remain outside semantic population content unless deliberately projected.
- A conformance fixture must demonstrate that the recorded `GatherPopulation` is exactly reproducible from the **provenance manifest plus the authoritative record closure it references**.

A future order-sensitive population mode is deliberately deferred; it is not a missing V1 schema decision.

## 16. Fan-in and disjoint input targets

**Superseded (2026-11-27):** this section used to specify the producer-routed edge record, the producer-side output-policy record (disposition → activated edge set), and the AND-join over routed edges. Those records were removed with the 0.5.1 surface; their replacements are in §16A. It also stated an input-coherence law under which overlapping projections coexisted when their values agreed and a disagreement recorded an input-conflict fact and an `input_conflicted` disposition; that law is withdrawn by owner decision on the same date (consumer-admission decision log).

A consumer's required inputs are a conjunction: it is admitted once each of them has resolved (plan §5.3). Each incoming binding preserves source resolution/evidence reference, target path/scope, access semantics, and exact immutable value. The targets of one Summon's inputs must be disjoint: validation refuses two inputs whose targets are identical or nested as `overlapping_input_targets`, from the declared targets alone, whatever the values. There is therefore no input-conflict record and no pre-Waking terminal disposition for inputs.

A tree value is never recursively unioned with another. Divergent values remain separate unless the workflow binds them at distinct targets and an explicit merge/reconciliation Summon computes a new immutable value; an "assert these agree" intent is likewise an explicit check Summon. No fan-in `join_mode` field is required.

A Publish boundary Summon has no slots and therefore no outgoing value binding. Its disposition, including `publish_ambiguous`, is a fact that diagnosis/notification/review consumers may declare conditions on and read through `<publish>.disposition`; a Publish whose admission an upstream `publish_ambiguous` could satisfy (an automatic re-Publish) is refused by validation.

## 16A. Consumer admission and conditional fan-in record shape

The durable authored relation is **producer fact dependency + consumer-owned
eligibility**. The disjoint-target rule of §16 is static and holds for every
admission alternative.

**Landed families** (each independently versioned; `CANONICAL_RECORD_SCHEMA`
is not bumped; consumer-admission decision log, 2026-11-25 to 2026-11-27):

- `AdmissionDecision` (schema 2): the writing continuation (`owner`); the
  causal key {scope continuation, consumer, scope path, sorted anchors};
  the admission kind (`when` / `first_visit` / `again`); the normalized
  alternative; per-condition evidence (the fact read and its settling fate
  record); the Activation, its `ResolvedInputSet`, and for a loop entry the
  visit it mints. Admitted in one registry transaction with that
  Activation, input set and visit, after every body is preserved. A
  same-key claim with a different body is a divergent claim.
- `ResolvedInputSet` with an `admission` member: per authored input, a
  pinned value with its resolution kind (`same_visit`, `previous_visit`,
  `enclosing_scope`, `exited_loop`) and optional guard proof, an explicit
  absence, a given value, or a visit number / limit. A guard proof names the
  classifier Activation and its settling `ActivationResolution`, the label,
  and the membership boolean.
- `ActivationResolution` schema 4: the sorted, possibly empty `outcomes`
  set with exit selection evidence.
- `LoopVisit` schema 2: keyed by (scope continuation, loop entry, parent
  visit or root, ordinal); later visits name the `AdmissionDecision` that
  continued the loop.
- `Exhaustion` schema 2: the final visit and its decision-point anchors.
- `GroupResult`, `GroupStop`, and `MemberClaim` (`launch` / `cancel`, with
  `stop` and `settlement` defined but not yet written): each carries its
  owning continuation; `GroupStop` and `GroupResult` share the group
  occurrence key.
- An Activation origin `{"kind":"admission","decision":…}`, and a
  `GraphInstance` marked `"surface":"consumer_declared"`, which records its
  `definition_text` and carries no normalized-Ritual or elaborated-graph
  member.

Recovery of a consumer-declared branch follows its own lineage law: decisions
and Activations name each other, one decision per causal key, every visit
schema 2 and minted in order by the decision that names it. These families
are listed for completeness, not frozen: the schema-freeze obligations below
still apply to them.

A completed classification result makes a **set of outcome labels**
authoritative as part of a single resolved Activation. Independent
consumers may ask for different labels from it simultaneously.
Alternatives combining labels from the *same* completed classifier must be
evaluated as one atomic membership predicate, so overlapping true labels
do not generate multiple admission keys. Alternatives from independent
producers require explicit deterministic validation.

A conditionally required current-occurrence input's **selection basis**
must be derivable from authoritative records and stable across replicas,
recovery, and divergent continuation cuts. The classifier has to be
resolved successfully; absence of a record or a failed classifier is
*not* evidence that its label was absent. On a completed classifier with
no matching label, the consuming `ResolvedInputSet` pins an absent
source and that classifier's identity as the proof; no Activation is
minted for the unselected producer. A selected branch that failed or is pending is
never replaced from earlier visits.

The selected finite subset of statically named branch sources becomes
the join's current-occurrence required set. A zero-selected join may
admit after authoritative classifier settlement; a selected branch must
resolve or be handled explicitly through a failure contract. A
conditioned join with an Expansion/Gather member population requires a
distinct closure proof before its membership representation is frozen.

**Candidate choices awaiting conformance, not invitations to rederive the architecture:** the [conditional-admission record protocol](conditional-admission-record-freeze.md) now proposes normal-exit-zero successful empty sets, explicitly claimed nonzero exits, unioned selected-slot obligations, selector-source closure, proof-backed negative eligibility, atomic admission, lineage verification, exact-reuse witnesses, and one-vote-per-member cohort counting. The semantic laws are fixed as **implementation targets**, but the exact versioned outcome-set, witness, `AdmissionDecision`, and `ResolvedInputSet` bodies are **not frozen**. Verify the candidate against the [adversarial corpus](conditional-outcomes-and-causal-eligibility.md), current real-binary tests, and crash cuts before freezing the new record schemas. Staged codecs alone do not satisfy Registry admission or CAS traversal.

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

- exact standalone CLI spelling for Capture, Promotion/Advance, Publish, Interment/Resurrection, merge, force, history authoring, or inspection; the `0.3.0` Ritual Capture/Publish boundary-Summon semantics themselves are frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md);
- exact naming rules for named project-state lineages;
- exact user-facing terms/rendering for extinct/fossil clades;
- exact CLI selectors/options for Embalm/Exhume;
- exact retention-policy language and storage-provider configuration;
- exact mapped-expansion/gather surface syntax;
- boundary-Summon expansion-template eligibility and, if allowed, the required explicit GatherPopulation schema evolution;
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
12. old versioned identities remain interpretable/verifiable under the compatibility policy governing the version that promises them; before `1.0.0`, same-build durability remains strict but development representations may refuse cross-version input unless a narrower policy says otherwise; at `1.0.0`, every supported surface declares its own stability and evolution policy rather than inheriting one blanket rule;
13. arbitrary project/source states branch/merge without depending on external Git history;
14. every command Activation's exact immutable input resolution is reconstructable, through its `ResolvedInputSet`;
15. retry cannot silently consume a newly recorded branch state;
16. exact substitution remains distinct from content deduplication and produces a current ActivationResolution;
17. Capture can record external/manual state without a GraphInstance;
18. GraphInstance admission Capture occurs exactly once before entry Activations become eligible and pins `project.capture` independently of first consumer/scheduler order;
19. explicit Capture boundary Activations may occur later, remain inside the project Capture grant, and retain distinct Capture observation identity even for equal content;
20. Promotion and Publish remain separate authoritative events;
21. safe Publish creates-or-refuses without ceremonial destination pre-Capture and an established collision before mutation leaves the destination unchanged;
22. a Publish whose external mutation may be partial/uncertain records `publish_ambiguous`, retains established progress, and is not automatically replayed;
23. merge Publish preserves/captures the destination internally and records the merge result before external mutation;
24. force Publish cannot make GIWRI-displaced state unrecoverable and owns its preservation Capture inside the Publish transition;
25. an ambiguous Waking follows the effective `ambiguous_retry` contract, including safe-by-default private execution and unsafe-by-default Waking external-effect authority, without inventing a generic per-operation idempotency model or conflating it with `publish_ambiguous`;
26. the local object/materialization interfaces do not require logical content to be permanently tied to one physical store/path;
27. workflow Wakings cannot obtain selection/lifecycle/storage-admin authority by invoking GIWRI from inside the sandbox;
28. mapped expansion/collection/gather conformance covers duplicate content, unique keyed selection and reorder, recurrence through an expansion site, retry inside a map, partial per-member reuse, zero-cardinality, interruption around membership Record, terminal members without values, reproduction of population helpers from projected semantic facts, nested declared expansion using the same generic machinery, convergence of content-identical populations observed at distinct sites/visits, one-way manifest→population association with derived reverse lookup, byte-identical population reconstruction from manifest plus referenced authoritative record closure, and exclusion of timestamps/runtime observation IDs from ordinary population identity;
29. GatherPopulation schema 2 refuses any sixth disposition, and boundary-Summon expansion-template eligibility cannot bypass its explicit schema-evolution gate;
30. crash injection across resolved-input Record, Waking authorization, process execution, content Preserve, result Record, admission/explicit Capture, Publish mutation/progress, Activation terminal Record, and downstream eligibility reconstructs only states justified by recorded facts, never infers success from stray CAS bytes, never blindly retries a potentially effectful incomplete Waking, and uses `publish_ambiguous` when external destination completion cannot be established;
31. every newly authoritative record references only CAS values whose required Preserve durability boundary was already satisfied;
32. explicitly atomic RecordRegistry record groups recover all-or-nothing, including Grimoire plus initial Root and the terminal record groups required by command and boundary execution semantics;
33. multi-predecessor fan-in binds disjoint targets only, refuses identical or nested input targets statically, and never turns divergent tree values into a recursively merged tree without explicit workflow computation;
34. divergent operands remain explicitly bindable from their actual producers at distinct targets;
35. a resolved classifier's **set** of labels is canonical and source-contract-verifiable, including empty sets and multiple co-holding labels, while failures have no set to interpret as empty;
36. independent consumer `when` conditions can select multiple branches from one classifier, but overlapping labels of that same completed classifier never admit the **same consumer** more than once;
37. a conditional current-occurrence input reconstructs the exact classifier fact and selected-source or explicit negative `Absent` proof at each parent-qualified visit, and never falls back to a historical source;
38. a separate ordinary historical/optional source still supports the intended bounded causal-latest lookup without accidentally inheriting the conditional-source fencing rule;
39. all subsets of statically named heterogeneous branches reconverge deterministically, including zero selected, selected pending/failed, and independent classifier completion-order permutations;
40. a cohort member carrying multiple matching labels counts **once** per declared member criterion, not once per label;
41. a mixed conditional-branch plus Expansion/Gather join closes exactly the selected finite population with correct mapped occurrence identities and zero cardinality;
42. crash/recovery and sibling continuations do not infer negative eligibility from missing facts, do not read from unselected lineage cuts, and do not change a pinned `ResolvedInputSet` after admission;
43. exact reuse verifies and transfers the entire canonical authored outcome set under the same pinned selector/slot contract, preserving a current-run `ActivationResolution` without a fictitious Waking.

Remote/tiered-storage conformance can arrive later, but before that feature ships it must additionally prove the cases in [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md). Shared-machine mode likewise remains deferred until the portable/local substrate is conforming.

The goal is not to design every future feature before writing code. It is to make sure the first bones are shaped so later systems do not have to break them to learn from the dead.
