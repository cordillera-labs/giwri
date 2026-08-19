# GIWRI architecture-freeze synthesis

**Status:** architecture-review artifact, not yet canonical execution semantics  
**Branch reviewed:** `agent/empirical-agentic-graph-engineering`  
**Related PR:** #7, `frame GIWRI as empirical agentic graph engineering`  
**Purpose:** freeze the proposed architecture long enough to examine it as a whole, identify contradictions and overdesign, decide which commitments survive, and define the bounded reconciliation work required before durable schema freeze and implementation.

This document records the result of that review. It deliberately does **not** silently rewrite the canonical architecture documents. Where this synthesis contradicts current wording, especially the absolute static-topology law, the contradiction is called out and a reconciliation plan is given at the end.

The current architecture is broadly viable. The central design survives: GIWRI should be a semantically generic, local-first graph execution engine with a deliberately boring execution kernel and unusually rich immutable evidence. The main architecture correction is that the current absolute rule that runtime may only traverse a fully precomputed graph is too strong. Real agentic and analysis workflows require a narrower form of runtime multiplicity: a declared expansion site may consume a committed finite collection and instantiate mapped activations of an already declared operation. That is materially different from dynamic dependency discovery or arbitrary runtime construction of new topology.

The corrected architectural boundary is therefore:

> The pinned definition declares executable templates, expansion sites, and permitted connectivity. Runtime execution may traverse declared control and instantiate finite mapped activations at declared expansion sites from committed collection values. Runtime execution may not introduce an undeclared executable definition or connectivity relation.

The exact sentence above does not need to be treated as final canonical wording, but its semantic boundary should survive reconciliation.

---

## 1. Architecture frame that survives review

GIWRI's core architecture should continue to be organized around the following principles:

- **Boring execution kernel, rich immutable evidence.** The kernel executes pinned definitions, resolves work, commits authoritative facts, and exposes enough typed evidence for later analysis. It does not contain workflow-specific scientific interpretations.
- **Semantic opacity.** GIWRI does not know that one node is an agent, another a validator, another a scorer, another a planner, or another a renderer. Those are workflow-level meanings expressed using generic graph operations.
- **Immutable shared artifacts, private mutable state, and explicitly declared effects.** Authority over committed evidence remains engine-owned.
- **Artifact causality remains acyclic.** Control may recur through bounded explicit recurrence, but realized execution history is an acyclic provenance structure.
- **Execution identity is layered.** A declared operation, a semantic activation, and a physical attempt are different entities.
- **Reuse is substitution, not retroactive erasure of current-run identity.** A current activation may resolve from compatible committed evidence without a new physical Waking.
- **Resume reconstructs work from committed facts.** It must not guess from process state or silently reinterpret a changed definition.
- **Empirical analysis sits outside the execution kernel.** Measurements, statistical interpretation, simulation, graph comparison, fault studies, and later optimization consume retained evidence rather than rewriting execution history.

The architecture should continue to prefer typed, durable facts over log prose wherever a later `--why` explanation or empirical study depends on the distinction.

---

## 2. Dynamic graph taxonomy

The phrase *dynamic graph* has been doing too much work. The architecture should distinguish three mechanisms explicitly.

### 2.1 Mapped activation multiplicity / declared fan-out

A declared expansion site consumes a committed finite collection and creates a finite set of mapped activations of a declared operation. The executable template and legal connectivity are known from the pinned definition; only the runtime cardinality and item bindings are discovered from data.

This mechanism is **required**.

### 2.2 Dynamic dependency discovery

Execution of one action reveals previously unknown artifact dependencies or causes the engine to re-evaluate dependency structure based on produced content.

This mechanism is **deferred**. It may eventually be useful, but it substantially complicates identity, invalidation, comparability, and explanation.

### 2.3 Arbitrary runtime topology construction

Runtime logic creates new executable definitions or previously undeclared connectivity relations.

This mechanism is **outside the current design center**. Supporting mapped activations does not imply supporting arbitrary runtime workflow synthesis.

---

# Architecture-critical issue records

## Issue 1 — Absolute static topology versus mapped runtime activation

**Current position**  
The current control semantics say that a Ritual defines the complete possible graph before runtime and that execution may only traverse it.

**Evidence**  
The Corpbook workflow analysis shows a generic pattern in which a runtime-produced finite collection drives downstream repeated work. This is not domain-specific to code review: decomposition produces a collection, mapped workers operate on items, gathers aggregate results, and later mapped stages may repeat the pattern. Comparable mechanisms exist across mature workflow systems under different names.

**Mechanisms under consideration**

1. Pre-elaborate every possible item before execution.
2. Allow finite mapped activations only at declared expansion sites.
3. Allow general runtime topology mutation.

**Trade-offs**

- Full pre-elaboration preserves the strongest inspectability claim but cannot represent unknown runtime cardinality without artificial bounds or workflow-specific preprocessing.
- Declared mapped expansion preserves inspectable executable structure while admitting runtime multiplicity.
- General mutation is maximally expressive but weakens identity, reproducibility, static analysis, comparison, and explanation.

**Decision:** **REFINE**

**Invariant**  
Runtime may instantiate finite mapped activations only where the pinned definition already declares the expansion site, executable template, and permitted relation to upstream/downstream structure. Runtime may not create an undeclared executable definition or connectivity relation.

**Persistence / provenance consequence**  
Expansion itself becomes durable evidence. The engine must retain which expansion site fired, what committed collection drove it, which policy applied, what items were instantiated, and which activation corresponds to each item.

**`--why` requirement**  
For any mapped activation, `--why` must be able to answer which expansion site created it, which committed collection item it was bound to, and why that item was eligible.

**Required fixture**  
Adaptive finite map from a runtime-produced collection, followed by gather.

**Uncertainty**  
Exact schema and item identity semantics remain open and block durable schema freeze.

---

## Issue 2 — Number and meaning of graph representations

**Current position**  
Current documents mostly distinguish authored definitions, elaborated static graphs, and realized execution.

**Evidence**  
Mapped expansion introduces an execution-time structure that is neither an authored definition revision nor merely a path through a completely enumerated graph.

**Mechanisms under consideration**

- Keep a three-stage model and fold mapped expansion into realized history.
- Make runtime expansion records explicit between pre-execution elaboration and realized activation history.

**Trade-offs**  
Folding expansion into generic realized history reduces record types but loses the distinction between a committed finite membership decision and later execution of those members.

**Decision:** **REFINE**

**Invariant**  
The architecture should distinguish at least:

1. authored definition revision;
2. pre-execution elaborated representation;
3. runtime expansion records;
4. realized activation/provenance graph.

**Persistence / provenance consequence**  
Expansion membership must be queryable independently of whether individual mapped activations later execute, reuse, fail, or remain pending.

**`--why` requirement**  
Explanations must distinguish “this relation was declared,” “this site expanded because of this collection,” and “this activation actually ran/reused/failed.”

**Required fixture**  
Interrupt after expansion membership commits but before any child Waking, then resume.

**Uncertainty**  
Naming of these representations remains open; the distinction does not.

---

## Issue 3 — Dynamic dependency discovery

**Current position**  
The current architecture excludes runtime creation of new dependencies.

**Evidence**  
Some workflow systems intentionally support content-dependent dependency discovery, but GIWRI's current empirical architecture gains substantial leverage from preserving a declared causal envelope.

**Mechanisms under consideration**

- Support content-dependent DAG re-evaluation in V1.
- Defer it while reserving schema space for later provenance-bearing discovery.

**Trade-offs**  
Dynamic dependency discovery increases expressive power but complicates definition identity, invalidation, `--why`, reuse equivalence, and longitudinal comparison.

**Decision:** **DEFER**

**Invariant**  
Mapped runtime multiplicity must not be implemented as a back door for undeclared dependency discovery.

**Persistence / provenance consequence**  
No V1 record family is required for arbitrary discovered dependencies beyond declared mapped expansion.

**`--why` requirement**  
If a future version adds this feature, explanations must identify both the discovery event and the evidence that justified each new dependency.

**Required fixture**  
None for V1; retain as a future research fixture.

**Uncertainty**  
Whether a constrained future form is valuable enough to justify the complexity remains open.

---

## Issue 4 — Arbitrary runtime topology construction

**Current position**  
Not part of the architecture.

**Evidence**  
The workflows motivating current changes need finite mapped activations, not runtime invention of new executable node types or arbitrary connectivity.

**Decision:** **DEFER**

**Invariant**  
Supporting runtime collections does not imply supporting arbitrary workflow synthesis.

**Persistence / provenance consequence**  
None required before schema freeze beyond making the declared-template boundary explicit.

**`--why` requirement**  
An activation should always trace to a declared executable template in the pinned definition.

**Required fixture**  
A conformance test should reject an attempt to instantiate a mapped activation whose executable template or connectivity was not declared.

**Uncertainty**  
Future graph-generating workflows may motivate a separately designed mechanism.

---

## Issue 5 — Expansion and mapped-item identity

**Current position**  
Current identity documents define graph-instance identity and the Summon / Activation / Waking distinction but do not yet define runtime expansion identity.

**Evidence**  
A mapped collection may reorder, contain duplicate values, be reproduced exactly by reuse, or be regenerated stochastically. Ordinal position alone is therefore not a safe longitudinal identity.

**Mechanisms under consideration**

- Ordinal-only mapped IDs.
- Content-addressed mapped IDs.
- Explicit occurrence identity plus content digest and optional workflow-provided key.

**Trade-offs**  
Content identity alone collapses duplicate occurrences; ordinal identity is unstable under reorder; workflow keys may not always exist or be unique.

**Decision:** **REOPEN**

**Invariant**  
Mapped identity must distinguish occurrence identity from content equality.

A likely record hierarchy is:

- `ExpansionSiteId`
- `ExpansionInstanceId`
- `CollectionResultId`
- `MappedItemId` as an occurrence within that collection
- `MappedItemContentDigest`
- optional `MappedItemKey`
- `ActivationId`
- `WakingId`

Ordinal position may be retained as ordering/display metadata, not as the sole durable identity.

**Persistence / provenance consequence**  
An expansion instance should link the graph instance, expansion site, causal visit, collection result, expansion-policy digest, continuation branch, cardinality, membership, and item-to-activation mapping.

**`--why` requirement**  
Explain the mapped occurrence, its content/key, the collection that contained it, and the activation derived from it.

**Required fixture**  
Stable-key map with reorder and duplicate-content cases.

**Uncertainty**  
Exact rules for keys, duplicate keys, canonical ordering, and content-digest domains require focused study before schema freeze.

---

## Issue 6 — Gather completeness and zero-cardinality expansion

**Current position**  
Fan-out/gather exists conceptually, but static cardinality assumptions are embedded in several current descriptions.

**Evidence**  
Once cardinality is data-dependent, gather correctness depends on a committed expected membership set rather than on observing whichever outputs happen to exist.

**Mechanisms under consideration**

- Infer gather completeness from produced outputs.
- Commit expansion membership first, then resolve gather against that membership.

**Trade-offs**  
Output inference cannot distinguish “not yet produced,” “failed,” “skipped,” and “not a member.” A committed membership manifest gives stronger recovery and explanation semantics at the cost of another durable record.

**Decision:** **REOPEN** for schema details; **RETAIN** the semantic requirement.

**Invariant**  
Expansion membership must become authoritative before children become eligible. Gather completion is evaluated against that authoritative membership.

A zero-cardinality expansion is a valid committed empty membership. GIWRI should not globally equate an empty map with a semantic `SKIPPED` result; downstream control policy may decide what empty means.

**Persistence / provenance consequence**  
Need a gather/completion manifest that preserves expected membership, per-item resolution, completeness state, and the zero-member case.

**`--why` requirement**  
Explain why gather is waiting, complete, failed, or validly empty, including the expected member set and each unresolved member.

**Required fixture**  
Zero-item map; one-item contract failure; one pending member after interruption; partial mapped reuse.

**Uncertainty**  
Exact gather policies for failed/skipped/abandoned members require explicit schema and control semantics.

---

## Issue 7 — Fan-out cardinality versus concurrency

**Current position**  
Current architecture explicitly separates fan-out count from worker concurrency.

**Evidence**  
Runtime mapping strengthens rather than weakens this distinction: a collection may contain many items while execution remains serial or bounded by a small worker pool.

**Decision:** **RETAIN**

**Invariant**  
Cardinality answers “how many semantic activations exist”; concurrency answers “how many eligible Wakings may execute simultaneously.”

**Persistence / provenance consequence**  
Expansion membership and scheduling/resource observations remain separate.

**`--why` requirement**  
The engine should be able to explain that an activation exists because of mapping even if it has not yet been scheduled due to concurrency or resource limits.

**Required fixture**  
Large finite map with worker count one, then the same map with higher concurrency.

**Uncertainty**  
None architecture-critical.

---

## Issue 8 — Recurrence versus mapped expansion

**Current position**  
Retries and revenance are distinct; recurrence creates new activations when control revisits a declared operation.

**Evidence**  
Mapped expansion introduces another source of multiplicity that must not be confused with either retries or recurrence.

**Decision:** **REFINE**

**Invariant**  
A mapped child is a distinct semantic activation caused by an expansion membership relation. A retry is another Waking of that same activation. A recurrence/revenance creates a new semantic visit. If control revisits the same expansion site, that visit creates a new `ExpansionInstance` even when it references the same immutable collection result.

**Persistence / provenance consequence**  
Expansion instances require causal-visit identity, not merely `(site, collection)` identity.

**`--why` requirement**  
Explain whether multiplicity came from mapping, retry, or recurrence.

**Required fixture**  
Map inside bounded recurrence with one child retry.

**Uncertainty**  
Exact field names are open.

---

## Issue 9 — Summon, Activation, Waking, retry, and revenance

**Current position**  
The current distinctions are sound.

**Decision:** **RETAIN**

**Invariant**

- A **Summon** is a declared executable operation/template.
- An **Activation** is one semantic execution obligation/visit.
- A **Waking** is one physical attempt.
- A **retry** is another Waking for the same Activation.
- A **revenance** is a later semantic activation created by control recurrence.
- Exact reuse may resolve a new Activation without a new Waking.

**Persistence / provenance consequence**  
Mapped expansion adds another causal parent for Activation creation but does not replace these identities.

**`--why` requirement**  
Every activation should expose why it exists and every Waking should expose which activation it attempted.

**Required fixture**  
Fresh activation, retry, recurrent activation, and exact-substituted activation all sharing one Summon.

**Uncertainty**  
None architecture-critical.

---

## Issue 10 — Resume after mapped expansion

**Current position**  
Resume reconstructs the wake list from committed history under the exact pinned definition.

**Evidence**  
If a runtime collection already committed and expansion membership already committed, ordinary resume must not rerun the producer and silently obtain a different member set.

**Decision:** **REFINE**

**Invariant**  
Resume reconstructs pending work from committed expansion membership. Once a collection result and its expansion instance are authoritative, ordinary resume uses them. Re-executing a stochastic producer to obtain a different collection is new execution semantics and requires a new graph instance, explicit migration, or other explicit branch mechanism.

**Persistence / provenance consequence**  
Collection commitment and expansion membership must be durable before downstream execution begins.

**`--why` requirement**  
Explain whether a mapped member is pending because it was committed before interruption, rather than because the producer was rerun.

**Required fixture**  
Map + interruption + resume at every boundary around collection commit, expansion commit, first child start, and partial child completion.

**Uncertainty**  
Concurrent independent resumes of the same unfinished graph remain a separate blocker.

---

## Issue 11 — Visibility, routing, and capability as causal provenance

**Current position**  
Current architecture preserves declared inputs, bindings, resources, capabilities, effects, and environment information, but visibility is not yet fully modeled at activation granularity.

**Evidence**  
Corpbook demonstrates that what a worker can see is not incidental configuration: scoped visibility can directly cause a miss, a fallback path, or a different result.

**Mechanisms under consideration**

- Store only declared inputs.
- Also preserve the effective activation envelope: artifact visibility, mapped bindings, prior-evidence bindings, capability/resource envelope, runtime/tool/environment contract, and relevant denied/missing visibility facts.

**Trade-offs**  
Richer visibility provenance improves explanation and reuse safety but risks over-capturing environment state or secrets.

**Decision:** **REOPEN** for exact schema; **REFINE** the architecture.

**Invariant**  
The engine should preserve a reconstructable effective activation envelope without indiscriminate environment capture.

**Persistence / provenance consequence**  
Visibility/capability differences that can change semantics must participate in exact-reuse eligibility and activation-level comparability.

**`--why` requirement**  
The kernel can answer what was visible, bound, missing, or denied. It must not make a domain claim that a particular artifact was “necessary evidence.”

**Required fixture**  
Scoped-visibility miss followed by a richer-context branch.

**Uncertainty**  
Boundary between declared envelope, safely observed envelope, and unrecorded ambient environment requires concrete record design.

---

## Issue 12 — Process completion versus authoritative commit

**Current position**  
Current documents already distinguish process execution, contracts, publication, and committed history, but the exact durable transition protocol is not frozen.

**Evidence**  
A process may exit zero while outputs are missing or invalid. CAS blobs may exist before logical publication. A crash between blob durability and metadata commit must not cause the engine to infer that an activation resolved.

**Decision:** **REOPEN**

**Invariant**  
These are distinct facts:

1. Waking started;
2. process terminated;
3. result contract validated;
4. candidate output objects became durable;
5. authoritative logical outputs were published;
6. `ActivationResolution` was committed.

External effects are outside this atomic publication boundary.

**Persistence / provenance consequence**  
Need explicit attempt lifecycle phases, publication commit identity, and activation-resolution records. CAS object presence alone is never authoritative proof of publication.

**`--why` requirement**  
Explain whether a failed/resumable activation stopped at process, contract, object-durability, publication, or resolution stage.

**Required fixture**  
Crash injection at every publication boundary.

**Uncertainty**  
Exact transaction strategy and recovery scan behavior must be fixed before durable schema freeze.

---

## Issue 13 — External effects and ambiguous retry safety

**Current position**  
Effects are declared, but the current persistence model does not yet represent the ambiguity between “attempted,” “confirmed,” and “unknown after crash/network loss.”

**Evidence**  
For external systems, the engine cannot generally guarantee exactly-once behavior. Retrying an operation whose effect may already have occurred can duplicate irreversible work unless the operation provides an idempotency/deduplication strategy or other retry-safety basis.

**Decision:** **REOPEN**

**Invariant**  
GIWRI must not claim generic exactly-once external effects. An ambiguous effect may be `unknown`, and automatic retry after ambiguity is forbidden unless an explicit safety basis permits it.

**Persistence / provenance consequence**  
Need effect resource/operation identity, effect-attempt identity, associated Waking, effect state (`not_started`, `attempted`, `confirmed`, `failed`, `unknown` or equivalent), idempotency/dedupe strategy, retry-safety basis, and optional compensation linkage.

**`--why` requirement**  
Explain why an effectful activation is blocked from retry, why retry is safe, or what evidence confirms the effect.

**Required fixture**  
Ambiguous external effect followed by forbidden automatic retry; separate fixture with explicit idempotency key permitting retry.

**Uncertainty**  
Exact effect-state vocabulary and compensation model remain open.

---

## Issue 14 — Reuse, substitution, and prior evidence

**Current position**  
Current docs correctly separate exact substitution from executing with prior evidence, but terminology still risks conflating “reuse” of output with “reuse” of evidence as context.

**Evidence**  
A workflow may need at least four different behaviors:

1. exact substitution from compatible committed result;
2. policy/evidence-based substitution if retained as a feature;
3. forced fresh execution;
4. fresh execution with prior evidence bound as an input/context source.

**Decision:** **REFINE**

**Invariant**  
Substitution answers whether a new Waking is necessary. Prior-evidence binding answers what historical evidence is visible to a fresh Waking. They are independent decisions.

For mapped workflows, exact substitution of a deterministic collection producer may reuse the same immutable collection value, but the current graph instance still receives a new `ExpansionInstance`; its mapped child activations are current-run activations and may independently substitute or execute.

A stochastic producer executed fresh produces a new collection observation and therefore a new expansion observation even when values happen to be equal.

**Persistence / provenance consequence**  
Need `ReuseDecision` and `PriorEvidenceBinding` or equivalent typed records rather than one overloaded reuse flag.

**`--why` requirement**  
Explain whether an activation did not run because of exact substitution, or did run with prior evidence available.

**Required fixture**  
Deterministic collection exact reuse; stochastic collection fresh execution; child-level mixed reuse.

**Uncertainty**  
Whether non-exact policy substitution belongs in the first durable schema should be decided explicitly.

---

## Issue 15 — Definition history, expansion sites, and migration

**Current position**  
GIWRI separates immutable exact definition revisions from longitudinal lineage and pins each graph instance to an exact definition/elaborated graph.

**Evidence**  
Mapped expansion does not create a new definition revision; however, expansion sites are authored definition entities that need stable lineage across revisions.

**Decision:** **REFINE**

**Invariant**  
An expansion site belongs to the definition. An `ExpansionInstance`, collection item, activation, and Waking belong to execution evidence. Runtime expansion never mutates the pinned definition revision.

Changed definitions during unfinished work require explicit migration/fork semantics, not silent resume under different meaning.

**Persistence / provenance consequence**  
Add expansion-site lineage and an explicit definition migration/fork record or equivalent.

**`--why` requirement**  
Explain both the exact definition revision governing execution and the longitudinal identity of the expansion site when comparing revisions.

**Required fixture**  
Definition migration while a prior graph instance has a partially completed expansion.

**Uncertainty**  
Exact migration semantics remain schema-level work.

---

## Issue 16 — Divergent continuation and concurrent resume

**Current position**  
Decentralized project state correctly rejects last-writer-wins history, but the hard case of independently resuming the same unfinished graph instance on multiple replicas remains unresolved.

**Evidence**  
Two replicas can share the same committed frontier and independently continue execution. Their observations must not be silently merged as if there had been one scheduler timeline.

**Mechanisms under consideration**

- single-writer lease/epoch;
- explicit `ContinuationId` / execution branch identity;
- forking graph-instance identity on resume;
- another causal-branch model.

**Trade-offs**  
Single-writer coordination weakens local-first/decentralized operation. New graph IDs may lose the useful fact that both continuations descend from one unfinished instance. Explicit continuation identity adds schema complexity but preserves ancestry.

**Decision:** **REOPEN**

**Invariant**  
Independent continuations from the same committed frontier must remain distinguishable in authoritative history.

**Persistence / provenance consequence**  
Need `ExecutionContinuation` or equivalent branch/epoch identity below or alongside `GraphInstanceId`.

**`--why` requirement**  
Explain which continuation produced an activation/Waking and where that continuation branched from prior committed history.

**Required fixture**  
Two replicas resume the same unfinished graph from the same frontier and later exchange evidence.

**Uncertainty**  
This is a direct durable-schema blocker.

---

## Issue 17 — Empirical hierarchy and statistical independence

**Current position**  
EAGE treats workflow execution itself as an experimental system and preserves unusually rich run evidence.

**Evidence**  
Mapped activation creates hierarchical and correlated observations. Sibling activations from one decomposition are not automatically independent samples; reruns under the same definition may share graph-level treatments and environment; retries are repeated attempts of one semantic activation.

**Decision:** **REFINE**

**Invariant**  
Preserve the evidence hierarchy without encoding a false statistical-independence claim:

`definition revision -> graph instance -> expansion site -> expansion instance -> mapped item -> activation -> Waking/retry -> outcome/evidence`

This is a provenance hierarchy, not an IID declaration.

**Persistence / provenance consequence**  
Comparison fingerprints/covariates must be available at activation level where visibility, mapped binding, environment, or policy can differ within one graph instance.

**`--why` requirement**  
`--why` remains causal/execution explanation, not statistical inference. Higher layers can use the same evidence for clustered or hierarchical analysis.

**Required fixture**  
Stochastic partition rerun with sibling mapped observations preserved as related but distinct evidence.

**Uncertainty**  
Statistical estimators and causal analysis remain outside the kernel and do not block schema freeze once required covariates are preserved.

---

## Issue 18 — Semantic genericity

**Current position**  
GIWRI is intentionally generic about node purpose.

**Evidence**  
The Corpbook analysis uses domain concepts such as decomposition, planner shards, claims, reviewers, and validators, but each maps cleanly to generic execution structures: commands, collections, mapped activations, bindings, gathers, branches, retries, outcomes, and effects.

**Decision:** **RETAIN**

**Invariant**  
Do not add first-class GIWRI ontology for agent, auditor, validator, claim, subsystem, reviewer, scorer, candidate, planner, or similar workflow-domain roles.

**Persistence / provenance consequence**  
Schema names should describe generic execution relationships rather than Corpbook-specific semantics.

**`--why` requirement**  
The engine can explain bindings, visibility, branch decisions, mapped membership, outcomes, and provenance. Domain tooling may layer richer interpretation on those facts.

**Required fixture**  
Run the same map/gather primitives in a non-code-review workflow.

**Uncertainty**  
None architecture-critical.

---

# Focused dynamic-fan-out study required before schema freeze

The high-level architectural decision to support declared runtime mapped multiplicity is made. What remains is a focused comparative study specifically to freeze mapped identity, collection, gather, interruption, and reuse semantics.

The study should inspect at least:

- Airflow dynamic task mapping;
- Argo loops / runtime parameter fan-out;
- Nextflow channel-driven repeated process invocation;
- LangGraph runtime map/reduce and checkpoint behavior;
- Snakemake checkpoint-driven dynamic dependency behavior as a contrast case;
- Prefect mapping as an optional additional comparison.

The study should answer, at minimum:

1. How is each mapped item identified?
2. What happens if source ordering changes?
3. How are duplicate item values represented?
4. What happens when a collection grows or shrinks on rerun?
5. Is expansion itself persisted or reconstructed?
6. Are retries per item, per collection, or both?
7. What happens after interruption between expansion and child execution?
8. What are zero-cardinality semantics?
9. How does gather distinguish missing, failed, skipped, and empty?
10. Can mapped children reuse independently?
11. What happens when the collection producer itself is cached/reused?
12. How are nested maps represented?
13. Does ordering affect gather output or identity?
14. Which mechanisms are true mapped multiplicity versus dynamic dependency discovery?

This study blocks the exact mapped identity / collection / gather schema. It does **not** reopen whether GIWRI needs mapped multiplicity at all.

---

# A. Settled architecture

The following should be treated as settled unless implementation reveals a contradiction:

1. Boring execution kernel, rich immutable evidence.
2. Preserve observations; recompute interpretations.
3. GIWRI remains semantically generic about node purpose.
4. Artifact dependencies/casuality remain acyclic; bounded control recurrence may revisit declared operations.
5. Summon, Activation, Waking, retry, and revenance are distinct identities/relationships.
6. Fan-out cardinality is not concurrency.
7. Process exit, contract validity, output publication, activation resolution, and external-effect confirmation are distinct facts.
8. Immutable shared artifacts, private mutable state, and engine-private authority remain core boundaries.
9. Exact substitution and prior-evidence binding are separate decisions.
10. Resume reconstructs work from committed facts under an exact pinned definition.
11. Definition change during unfinished work requires explicit migration/fork semantics.
12. Copied evidence retaining the same observation ID is the same observation; independently executed work receives distinct IDs even when fingerprints match.
13. Analytics, causal/statistical interpretation, simulation, and optimization remain outside the execution kernel.
14. One graph instance is not automatically one statistical sample, and one mapped activation is not automatically IID with its siblings.
15. Runtime-produced finite collections may instantiate mapped activations at declared expansion sites.
16. Mapped expansion does not permit arbitrary undeclared runtime topology.

---

# B. Required refinements

Before canonical documentation can be considered reconciled, the architecture text must be refined to:

1. replace the absolute static-topology law with the declared-expansion boundary;
2. distinguish authored definition, pre-execution elaboration, runtime expansion records, and realized activation/provenance history;
3. define expansion sites, expansion instances, collection results, mapped items, and gather membership conceptually;
4. require expansion membership commit before child eligibility;
5. define zero-cardinality expansion as an explicit valid membership state;
6. preserve an effective activation visibility/capability/binding envelope;
7. include semantically relevant activation-level differences in exact-reuse eligibility;
8. preserve activation-level comparison covariates where graph-level fingerprints are insufficient;
9. introduce explicit activation-resolution/publication semantics;
10. clarify reuse terminology so substitution and prior evidence are not conflated;
11. add expansion-site lineage to definition history;
12. add explicit definition migration/fork semantics;
13. update Reference Rituals and roadmap ordering so mapped identity can be tested before schema freeze.

---

# C. Reopened blockers

The following must be resolved before the durable persistence schema is frozen:

1. mapped item identity, duplicate handling, ordering, and collection-result semantics;
2. gather/completion record and policies for failed/skipped/abandoned members;
3. divergent continuation / concurrent resume identity;
4. external-effect attempt, ambiguity, idempotency/dedupe, retry safety, and compensation records;
5. exact commit/publication protocol and crash recovery boundaries;
6. final vocabulary and records for substitution versus prior-evidence binding;
7. effective activation envelope and activation-level comparability/reuse identity.

These are schema-shape blockers. They are not reasons to pull analytics, distributed orchestration, or domain ontology into the kernel.

---

# D. Deferred questions

The following should remain deliberately deferred unless implementation pressure makes them unavoidable:

- arbitrary runtime topology construction;
- dynamic dependency discovery;
- automatic graph optimization;
- built-in statistical or causal-analysis algorithms;
- execution simulation engine;
- autonomous workflow search/evolution;
- exact Ritual surface syntax beyond what implementation needs;
- GUI editing;
- remote/distributed execution as a V1 requirement;
- domain-specific routing/validation semantics;
- ambient access tracing beyond the declared/effective activation envelope;
- richer graph composition features not required for the durable identity skeleton;
- Bell Tower/notification machinery beyond minimal generic hooks.

---

# E. Schema-freeze delta

The persistence freeze checklist should add or explicitly resolve the following record families/concepts:

1. **ExpansionSite** and expansion-site lineage.
2. **ExpansionPolicy** identity/digest.
3. **CollectionResult** as an immutable committed runtime value used for expansion.
4. **CollectionItem / MappedItem** occurrence identity, optional key, content digest, ordinal/order metadata, and canonicalization semantics.
5. **ExpansionInstance** linking graph instance, site, causal visit, collection, policy, continuation, cardinality, and commit state.
6. **ExpansionMembership** mapping each item occurrence to a semantic activation.
7. **Gather / CompletionManifest** containing expected membership, per-item resolution, completeness, and zero-member semantics.
8. **ActivationResolution** as an authoritative semantic resolution distinct from process exit.
9. **AttemptLifecycle** phases sufficient to distinguish process, contract, object durability, publication, and resolution.
10. **ArtifactPublicationCommit** or equivalent transaction identity.
11. **EffectAttempt / EffectObservation** with ambiguity, retry-safety, idempotency/dedupe, and compensation metadata.
12. **ReuseDecision** separate from **PriorEvidenceBinding**.
13. **EffectiveActivationEnvelope** for bindings, visibility, capabilities, resources, and relevant runtime/tool/environment identity.
14. **DefinitionMigration / Fork** record.
15. **ExecutionContinuation** or equivalent branch/epoch identity for divergent resume.
16. **Activation-level comparison/reuse fingerprint versioning** where graph-level identity is insufficient.

These are in addition to the existing freeze blockers around merge-safe lower-level IDs, timing semantics, actor/origin versus executor identity, decentralized reclamation/tombstones, and canonical encoding/digest agility.

---

# F. Reference Ritual delta

The Reference Ritual / conformance suite should be expanded with fixtures that force the architecture to answer the difficult cases before implementation accidentally chooses semantics:

1. adaptive finite map from runtime collection;
2. stable-key map with reorder and duplicate content;
3. hybrid semantic + deterministic decomposition;
4. scoped visibility miss;
5. partial mapped contract failure;
6. map + interruption + resume;
7. expansion crash matrix around collection and membership commit;
8. deterministic collection producer exact reuse;
9. stochastic collection producer fresh rerun;
10. mixed per-item child reuse;
11. map inside bounded recurrence;
12. ambiguous external effect with automatic retry forbidden;
13. explicit idempotency key permitting effect retry;
14. activation publication crash after CAS durability but before authoritative metadata commit;
15. definition migration with partially completed expansion;
16. divergent continuation from the same unfinished graph frontier;
17. copied observation identity versus independent comparable execution.

These fixtures should be treated as executable architecture tests, not merely examples.

---

# G. Documentation reconciliation plan

No canonical document should be edited piecemeal until the focused mapped-fan-out study has answered the schema-level questions above. After that study, reconcile the documentation in a bounded pass.

## `docs/control-execution-semantics.md`

- Replace the absolute “static topology, dynamic traversal” claim with the declared-expansion boundary.
- Add mapped expansion, collection commitment, membership, gather completeness, zero-cardinality, and interaction with recurrence/retry/reuse.
- Preserve the existing Summon / Activation / Waking / retry / revenance distinctions.

## `docs/empirical-agentic-graph-engineering.md`

- Remove or qualify the claim that the complete possible execution graph is always fully enumerated before execution.
- Describe the empirically relevant hierarchy including expansion sites/instances and mapped-item covariates.
- Make clear that runtime mapped multiplicity can remain experimentally inspectable without assuming IID observations.

## `docs/persistence-schema-freeze-requirements.md`

- Add the full schema-freeze delta from section E.
- Keep the existing blockers already identified by PR #7.
- Explicitly prevent schema freeze until mapped identity/gather, continuation, effects, publication, and effective activation envelope are resolved.

## `docs/workflow-tooling-failure-matrix.md`

- Split the current broad runtime-graph-mutation question into:
  1. declared mapped activation multiplicity;
  2. dynamic dependency discovery;
  3. arbitrary runtime topology construction.
- Add the focused fan-out comparison rows and failure cases.

## `docs/workflow-tooling-failure-matrix-research.md`

- Preserve the historical research conclusion that V1 should resist general runtime graph mutation.
- Add a clearly marked follow-up explaining that Corpbook evidence refines that conclusion: declared bounded runtime expansion is required, while general mutation remains deferred.
- Do not rewrite the document as though the contradiction never occurred.

## `docs/corpbook-code-review-workflow-analysis.md`

- Mostly retain as research evidence.
- Link to the reconciled canonical expansion semantics once they exist.
- Keep domain examples explicitly subordinate to generic GIWRI mechanisms.

## `docs/execution-identity-and-environment.md`

- Add activation-level comparability/reuse dimensions where mapped bindings, visibility, capability, or environment differ within one graph instance.
- Cross-link mapped occurrence identity and continuation identity once frozen.

## `docs/workflow-definition-lineage.md`

- Add expansion-site lineage.
- Distinguish authored definition, pre-execution elaboration, runtime expansion evidence, and realized activation history.
- Add explicit definition migration/fork semantics.

## `docs/decentralized-project-state.md`

- Resolve the unfinished-graph concurrent-resume problem with explicit continuation/branch/epoch semantics.
- Ensure evidence union preserves divergent continuations rather than collapsing them.

## `docs/technical-spec.md`

- Update the architecture snapshot to include declared runtime mapped multiplicity without importing domain-specific concepts.
- Reflect the final publication/effect/reuse identity boundaries.

## `docs/roadmap.md`

- Move mapped identity/collection/gather record design and its conformance fixtures ahead of durable persistence schema freeze.
- A static-only executable bootstrap remains acceptable.
- A static-only **frozen durable schema** is not acceptable.
- Richer recurrence, composition, Vigils, and other control features may remain later milestones where they do not block record identity.

## PR #7 description and README

- Update stale absolute static-topology language before merge.
- Do not merge PR #7 with the current architecture-law wording unchanged.

## Necro Engineering

No architecture correction is currently required in `cordillera-labs/necro-engineering`. Its existing separation is compatible with this synthesis: Necro Engineering owns experimental semantics and research practice; GIWRI supplies generic graph execution and evidence primitives. Later documentation can add cross-links once GIWRI's mapped-expansion terminology is canonical.

---

# Bounded documentation patch after the study

Once the focused dynamic-fan-out study is complete, the reconciliation should be implemented as two bounded conceptual commits on this branch rather than as a sprawling rewrite.

### Commit 1 — `refine runtime expansion and execution identity`

Touch:

- `control-execution-semantics.md`
- `empirical-agentic-graph-engineering.md`
- `execution-identity-and-environment.md`
- `workflow-definition-lineage.md`
- `technical-spec.md`
- `roadmap.md`

Purpose: establish the corrected runtime-expansion law, identity hierarchy, empirical hierarchy, and roadmap ordering.

### Commit 2 — `reconcile persistence and failure-mode findings`

Touch:

- `persistence-schema-freeze-requirements.md`
- `workflow-tooling-failure-matrix.md`
- `workflow-tooling-failure-matrix-research.md`
- README and PR #7 description as necessary

Purpose: make schema blockers and the refined failure-mode conclusion explicit while preserving the history of how the contradiction was discovered.

The Corpbook analysis should remain primarily a research artifact rather than being rewritten into a canonical spec.

---

# Freeze verdict

GIWRI's architecture is viable enough to proceed toward implementation, but the current absolute static-topology law is not viable as written.

The architecture should freeze around **declared structure with runtime-instantiated finite mapped activations**, not around either extreme of fully enumerated pre-runtime topology or arbitrary runtime graph mutation.

Implementation of a static-only bootstrap can begin before every richer control feature exists, but the **durable persistence schema should not be frozen** until the focused fan-out study and the reopened identity/commit/effect/visibility/continuation blockers are resolved and the canonical documentation is reconciled.

At that point GIWRI will have a coherent boundary: a generic execution kernel that can run mixed deterministic and non-deterministic workflows, preserve the causal structure of dynamic mapped work, resume from authoritative facts, explain its decisions, and expose enough immutable evidence for empirical agentic graph engineering without turning the kernel itself into an experimental-analysis framework.
