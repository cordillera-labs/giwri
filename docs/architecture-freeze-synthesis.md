# GIWRI architecture-freeze synthesis

**Status:** architecture-review artifact; key architecture decisions reconciled into current canonical semantics, with durable-schema blockers still open  
**Branch reviewed:** `agent/empirical-agentic-graph-engineering`  
**Related PR:** #7, `frame GIWRI as empirical agentic graph engineering`  
**Purpose:** freeze the proposed architecture long enough to examine it as a whole, identify contradictions and overdesign, decide which commitments survive, and define the bounded reconciliation work required before durable schema freeze and implementation.

**Superseded (2026-11-27), control model only:** where these records describe producer-side output policy, routed control edges, AND-joins, synthetic `skipped` results, or output-policy branches, they describe the producer-routed (push) control model that GIWRI has since removed. Current control is consumer-declared admission: a Summon records facts and declared outcome labels and never names its consumers. See [`../agent-plans/2026-11-07-consumer-declared-admission.md`](../agent-plans/2026-11-07-consumer-declared-admission.md) (§8 lists the supersessions) and [`conditional-outcomes-and-causal-eligibility.md`](conditional-outcomes-and-causal-eligibility.md). The records themselves are left as written.

This document records the result of that review. The issue records below preserve the review-time state of the architecture, including places where then-current documents contradicted the synthesis. They should therefore be read as **historical decision records**, not as a competing source of current canonical semantics. Where this synthesis identified a correction that has since been reconciled, the normative repository documents now win.

The architecture is broadly viable. The central design survives: GIWRI is a semantically generic, local-first graph execution engine with a deliberately boring execution kernel and unusually rich immutable evidence. The cross-cutting distributed-history formulation is now explicit in `causal-history-and-convergence-semantics.md`: authoritative history is an immutable causal fact graph, happens-before is an explicit partial order, and compatible replica histories converge by an identity-preserving commutative/associative/idempotent join rather than recency or merge direction. The main architecture correction discovered by this review was that the old absolute rule that runtime may only traverse a fully precomputed graph was too strong. Real agentic and analysis workflows require a narrower form of runtime multiplicity: a declared expansion site may consume a preserved finite collection and instantiate mapped activations of an already declared operation. That is materially different from dynamic dependency discovery or arbitrary runtime construction of new topology.

The corrected architectural boundary is:

> The pinned definition declares executable templates, expansion sites, and permitted connectivity. Runtime execution may traverse declared control and instantiate finite mapped activations at declared expansion sites from preserved collection values. Runtime execution may not introduce an undeclared executable definition or connectivity relation.

That boundary is now reflected in the current `control-execution-semantics.md`, `technical-spec.md`, and README. The remaining uncertainty is principally the exact durable identity and record shape for mapped collections/gathers and the other schema blockers listed below, not whether declared mapped multiplicity belongs in GIWRI.

---

## 1. Architecture frame that survives review

GIWRI's core architecture should continue to be organized around the following principles:

- **Boring execution kernel, rich immutable evidence.** The kernel executes pinned definitions, resolves work, records authoritative facts, and exposes enough typed evidence for later analysis. It does not contain workflow-specific scientific interpretations.
- **Semantic opacity.** GIWRI does not know that one node is an agent, another a validator, another a scorer, another a planner, or another a renderer. Those are workflow-level meanings expressed using generic graph operations.
- **Immutable shared artifacts, private mutable execution state, and explicitly declared external authority.** Filesystem mutation crosses through Capture/Publish; Waking effects are a separate authority dimension. Authority over recorded evidence remains engine-owned.
- **Artifact causality remains acyclic.** Control may recur through bounded explicit recurrence, but realized execution history is an acyclic provenance structure.
- **Causal order is explicit and partial.** Recorded relationships define happens-before; timestamps, UUID ordering, scheduler order, insertion order, and merge direction do not.
- **Compatible history convergence is algebraic.** Fact-layer merge preserves stable identities and is commutative, associative, and idempotent; legitimate concurrent claims survive, and a more complete fact set may make a derived projection diverged or ambiguous without retracting history.
- **Execution identity is layered.** A declared operation, a semantic activation, and a physical attempt are different entities.
- **Reuse is substitution, not retroactive erasure of current-run identity.** A current activation may resolve from compatible recorded evidence without a new physical Waking.
- **Resume reconstructs work from recorded facts.** It must not guess from process state or silently reinterpret a changed definition.
- **Empirical analysis sits outside the execution kernel.** Measurements, statistical interpretation, simulation, graph comparison, fault studies, and later optimization consume retained evidence rather than rewriting execution history.

The architecture should continue to prefer typed, durable facts over log prose wherever a later `--why` explanation or empirical study depends on the distinction.

---

## 2. Dynamic graph taxonomy

The phrase *dynamic graph* has been doing too much work. The architecture should distinguish three mechanisms explicitly.

### 2.1 Mapped activation multiplicity / declared fan-out

A declared expansion site consumes a preserved finite collection and creates a finite set of mapped activations of a declared operation. The executable template and legal connectivity are known from the pinned definition; only the runtime cardinality and item bindings are discovered from data.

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

**Current position at review time**  
The then-current control semantics said that a Ritual defined the complete possible graph before runtime and that execution could only traverse it. This contradiction has since been reconciled in the canonical control semantics.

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
Expansion itself becomes durable evidence. The engine must retain which expansion site fired, what recorded collection drove it, which policy applied, what items were instantiated, and which activation corresponds to each item.

**`--why` requirement**  
For any mapped activation, `--why` must be able to answer which expansion site created it, which recorded collection item it was bound to, and why that item was eligible.

**Required fixture**  
Adaptive finite map from a runtime-produced collection, followed by gather.

**Uncertainty**  
Exact schema and item identity semantics remain open and block durable schema freeze.

---

## Issue 2 — Number and meaning of graph representations

**Current position at review time**  
The documents mostly distinguished authored definitions, elaborated static graphs, and realized execution. The current architecture now explicitly reserves runtime expansion evidence as a distinct concern.

**Evidence**  
Mapped expansion introduces an execution-time structure that is neither an authored definition revision nor merely a path through a completely enumerated graph.

**Mechanisms under consideration**

- Keep a three-stage model and fold mapped expansion into realized history.
- Make runtime expansion records explicit between pre-execution elaboration and realized activation history.

**Trade-offs**  
Folding expansion into generic realized history reduces record types but loses the distinction between a recorded finite membership decision and later execution of those members.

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
Interrupt after expansion membership is recorded but before any child Waking, then resume.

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
Current identity documents define graph-instance identity and the Summon / Activation / Waking distinction but do not yet freeze runtime expansion identity.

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
Fan-out/gather exists conceptually, but the exact durable record shape remains open.

**Evidence**  
Once cardinality is data-dependent, gather correctness depends on a recorded expected membership set rather than on observing whichever outputs happen to exist.

**Mechanisms under consideration**

- Infer gather completeness from produced outputs.
- Record expansion membership first, then resolve gather against that membership.

**Trade-offs**  
Output inference cannot distinguish “not yet produced,” “failed,” “skipped,” and “not a member.” A recorded membership manifest gives stronger recovery and explanation semantics at the cost of another durable record.

**Decision:** **REOPEN** for schema details; **RETAIN** the semantic requirement.

**Invariant**  
Expansion membership must become authoritative before children become eligible. Gather completion is evaluated against that authoritative membership.

A zero-cardinality expansion is a valid recorded empty membership. GIWRI should not globally equate an empty map with a semantic `SKIPPED` result; downstream control policy may decide what empty means.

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
Resume reconstructs the wake list from recorded history under the exact pinned definition.

**Evidence**  
If a runtime collection already recorded and expansion membership already recorded, ordinary resume must not rerun the producer and silently obtain a different member set.

**Decision:** **REFINE**

**Invariant**  
Resume reconstructs pending work from recorded expansion membership. Once a collection result and its expansion instance are authoritative, ordinary resume uses them. Re-executing a stochastic producer to obtain a different collection is new execution semantics and requires a new graph instance, explicit migration, or other explicit branch mechanism.

**Persistence / provenance consequence**  
Collection commitment and expansion membership must be durable before downstream execution begins.

**`--why` requirement**  
Explain whether a mapped member is pending because it was recorded before interruption, rather than because the producer was rerun.

**Required fixture**  
Map + interruption + resume at every boundary around collection record, expansion record, first child start, and partial child completion.

**Uncertainty**  
Concurrent independent resumes of the same unfinished graph remain a separate blocker.

---

## Issue 11 — Visibility, routing, and capability as causal provenance

**Current position**  
Current architecture preserves declared inputs, bindings, resources, capabilities, effects, and environment information, but the exact activation-level durable envelope remains a schema question.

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
Visibility/capability differences that can change semantics must participate in exact-reuse eligibility and activation-level comparability. **Satisfied:** the exact-reuse key is a digest over the process-visible execution contract, and the composed scope list — the same composition view assembly performs, called rather than copied — is one of its members. A scope set that differs is a different key and therefore never substitutes. Mechanism is equally excluded: no host path, no materialization strategy, and no realization record identity reaches the key.

**`--why` requirement**  
The kernel can answer what was visible, bound, missing, or denied. It must not make a domain claim that a particular artifact was “necessary evidence.”

**Required fixture**  
Scoped-visibility miss followed by a richer-context branch.

**Uncertainty**  
Boundary between declared envelope, safely observed envelope, and unrecorded ambient environment requires concrete record design.

---

## Issue 12 — Process completion versus authoritative record

**Current position**  
Current documents distinguish process execution, contracts, publication, and recorded history, but the exact durable transition protocol is not frozen.

**Evidence**  
A process may exit zero while outputs are missing or invalid. CAS blobs may exist before logical publication. A crash between blob durability and metadata record must not cause the engine to infer that an activation resolved.

**Decision:** **REOPEN**

**Invariant**  
These are distinct facts:

1. Waking started;
2. process terminated;
3. result contract validated;
4. candidate output objects became durable;
5. authoritative logical outputs were published;
6. `ActivationResolution` was recorded.

External effects are outside this atomic publication boundary.

**Persistence / provenance consequence**  
Need explicit attempt lifecycle phases, publication record identity, and activation-resolution records. CAS object presence alone is never authoritative proof of publication.

**`--why` requirement**  
Explain whether a failed/resumable activation stopped at process, contract, object-durability, publication, or resolution stage.

**Required fixture**  
Crash injection at every publication boundary.

**Uncertainty**  
Exact transaction strategy and recovery scan behavior must be fixed before durable schema freeze.

---

## Issue 13 — External effects and ambiguous retry safety

**Current position**  
Effects are declared, but the exact persistence representation of “attempted,” “confirmed,” and “unknown after crash/network loss” is not frozen.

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
Current docs separate exact substitution from executing with prior evidence; exact durable vocabulary remains a freeze detail.

**Evidence**  
A workflow may need at least four different behaviors:

1. exact substitution from compatible recorded result;
2. policy/evidence-based substitution if retained as a feature;
3. forced fresh execution;
4. fresh execution with prior evidence bound as an input/context source.

**Decision:** **REFINE** — **resolved**.

**Invariant**  
Substitution answers whether a new Waking is necessary. Prior-evidence binding answers what historical evidence is visible to a fresh Waking. They are independent decisions.

That independence holds **vacuously**, and the resolution says so rather than adding a member to express it. `evidence-from` is statically valid only on the `execution_failed` and `contract_failed` branches, and a substitution source must have *resolved*; so a substituted Activation can never be the producer of an `evidence-from` edge, and a substituted consumer has already resolved its inputs before reuse planning is reached. The two never meet, and no `via_substitution` member is minted — a frozen member no fixture could exercise would be worse than the law stated here and pinned by static validation.

For mapped workflows, exact substitution of a deterministic collection producer may reuse the same immutable collection value, but the current graph instance still receives a new `ExpansionInstance`; its mapped child activations are current-run activations and may independently substitute or execute.

A stochastic producer executed fresh produces a new collection observation and therefore a new expansion observation even when values happen to be equal.

**Persistence / provenance consequence**  
`ReuseDecision` is its own record family, minted exactly where no other family can state the answer: every substitution — which records no `Waking` at all — and every `exact` miss, whose `Waking` records *that* planning missed and has nowhere to record which eligibility test refused. A Summon declaring `reuse = "never"` mints none: the resolved keyword plus the absence of a decision is the whole explanation, and a second record for a question the definition already answers is what the launch-authorization boundary refuses.

`PriorEvidenceBinding` is **not** minted, for the reason above: `evidence-from` is already recorded on the `ResolvedInputSet` and is unchanged.

A resolution's `basis` widens from an attempt identity to `waking | substitution`, discriminable by spelling, so a body written before the widening decodes unchanged.

**`--why` requirement**  
`why activation` renders the recorded decision: hit with its source and witness count, or miss with the eligibility test that refused. A `never` Summon is explained by the resolved keyword and the absence of any decision.

**Required fixture**  
Deterministic collection exact reuse; stochastic collection fresh execution; child-level mixed reuse.

**Uncertainty — closed as *no*.**  
Non-exact policy substitution does **not** belong in the first durable schema. `exact` is the author's determinism assertion and the only substitution the frozen vocabulary admits; evidence-based substitution would need a policy language, a comparability metric, and a way to record which of them applied, none of which the model has settled.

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
The architecture now uses explicit `ExecutionContinuation` ancestry to preserve divergent resume as sibling continuations rather than last-writer-wins history. Exact lower-level durable identity remains part of schema freeze.

**Evidence**  
Two replicas can share the same recorded frontier and independently continue execution. Their observations must not be silently merged as if there had been one scheduler timeline.

**Decision:** **REFINE / RESERVE IN SCHEMA**

**Invariant**  
Independent continuations from the same recorded frontier must remain distinguishable in authoritative history.

**Persistence / provenance consequence**  
`ExecutionContinuation` identity/ancestry must be durable below or alongside `GraphInstanceId`.

**`--why` requirement**  
Explain which continuation produced an activation/Waking and where that continuation branched from prior recorded history.

**Required fixture**  
Two replicas resume the same unfinished graph from the same frontier and later exchange evidence.

**Uncertainty**  
Concrete merge-safe identity construction remains a durable-schema requirement.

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

# Focused dynamic-fan-out study and schema freeze

The high-level architectural decision to support declared runtime mapped multiplicity is made. The exact mapped identity / collection / gather schema remains an explicit durable-schema blocker.

The comparative study agenda identified here remains useful evidence for that freeze work and should inspect at least:

- Airflow dynamic task mapping;
- Argo loops / runtime parameter fan-out;
- Nextflow channel-driven repeated process invocation;
- LangGraph runtime map/reduce and checkpoint behavior;
- Snakemake checkpoint-driven dynamic dependency behavior as a contrast case;
- Prefect mapping as an optional additional comparison.

The freeze work should answer, at minimum:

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

This blocks the exact mapped identity / collection / gather schema. It does **not** reopen whether GIWRI needs mapped multiplicity at all.

---

# A. Settled architecture

The following should be treated as settled unless implementation reveals a contradiction:

1. Boring execution kernel, rich immutable evidence.
2. Preserve observations; recompute interpretations.
3. GIWRI remains semantically generic about node purpose.
4. Artifact dependencies/causality remain acyclic; bounded control recurrence may revisit declared operations.
5. Summon, Activation, Waking, retry, and revenance are distinct identities/relationships.
6. Fan-out cardinality is not concurrency.
7. Process exit, contract validity, output publication, activation resolution, and external-effect confirmation are distinct facts.
8. Immutable shared artifacts, private mutable state, and engine-private authority remain core boundaries.
9. Exact substitution and prior-evidence binding are separate decisions.
10. Resume reconstructs work from recorded facts under an exact pinned definition.
11. Definition change during unfinished work requires explicit migration/fork semantics.
12. Copied evidence retaining the same observation ID is the same observation; independently executed work receives distinct IDs even when fingerprints match.
13. Analytics, causal/statistical interpretation, simulation, and optimization remain outside the execution kernel.
14. One graph instance is not automatically one statistical sample, and one mapped activation is not automatically IID with its siblings.
15. Runtime-produced finite collections may instantiate mapped activations at declared expansion sites.
16. Mapped expansion does not permit arbitrary undeclared runtime topology.
17. Independent resumed execution is represented through explicit continuation ancestry rather than last-writer-wins collapse.
18. Views are projections over authoritative immutable history; materialized trees, mutable project roots, indexes, caches, operator views, analytics, and physical whole/chunked representations do not become state authority merely because they are convenient projections.
19. Requests for additional authority, budget, review, clarification, or other judgment are ordinary typed workflow values and output-policy branches. GIWRI has no generic escalation operation; a Vigil selects among declared continuations and never widens an already-authorized Waking.
20. Semantic correspondence inside arbitrary artifacts is a domain-analysis concern, not a GIWRI identity primitive. Source-span/symbol continuity for Woundkeeping may be emitted as ordinary derived artifacts with GIWRI provenance.
21. Preserve has no hidden domain-specific semantic post-processing hook. Derived interpretation is explicit workflow computation over immutable values; storage-only representation/indexing work may remain transparent only when it does not manufacture new domain semantics.
22. Network authority is semantic extent, not a Boolean forever. The current all-or-nothing `network` capability is a coarse implementation point; future graduated authority may refine destination/domain/address, protocol, port/range, and resolver policy, with the complete effective extent retained in the Waking execution contract. Exact syntax and enforcement remain evidence-gated.
23. Filesystem authorization must remain attached to the filesystem object actually authorized across check/use boundaries. A pathname inspected as one object and later re-resolved to bind another violates the frozen execution-view contract.

---

# B. Reconciliation results

The architecture review identified the following required refinements. The semantic boundaries themselves have now been incorporated across the current repository documents; items whose **record shape** remains open continue as schema blockers in section C and `persistence-schema-freeze-requirements.md`.

1. replace the absolute static-topology law with the declared-expansion boundary — **reconciled**;
2. distinguish authored definition, pre-execution elaboration, runtime expansion records, and realized activation/provenance history — **architecturally reconciled; exact record names still open**;
3. define expansion sites, expansion instances, collection results, mapped items, and gather membership conceptually — **reconciled conceptually; exact schema open**;
4. require expansion membership record before child eligibility — **retained invariant**;
5. define zero-cardinality expansion as an explicit valid membership state — **retained invariant**;
6. preserve an effective activation visibility/capability/binding envelope — **retained invariant; exact schema open**;
7. include semantically relevant activation-level differences in exact-reuse eligibility — **retained invariant**;
8. preserve activation-level comparison covariates where graph-level fingerprints are insufficient — **retained invariant**;
9. introduce explicit activation-resolution/publication semantics — **reconciled conceptually; transaction record shape open**;
10. clarify reuse terminology so substitution and prior evidence are not conflated — **reconciled semantically**;
11. add expansion-site lineage to definition history — **reserved requirement**;
12. add explicit definition migration/fork semantics — **reserved requirement**;
13. keep mapped identity/conformance work ahead of durable schema freeze — **reconciled in freeze requirements**;
14. generalize the state-view law from documents/files to all GIWRI-controlled projections — **reconciled in `technical-spec.md`, `storage-and-execution-view-semantics.md`, `state-transition-and-dataflow-semantics.md`, and README**;
15. remove the proposed generic escalation primitive and express petitions through typed result values, output policy, and Vigils — **reconciled in `technical-spec.md`, `control-execution-semantics.md`, and `roadmap.md`; persistence explicitly reserves no escalation record family**;
16. keep stable semantic sub-artifact correspondence out of the kernel — **reconciled as a genericity boundary; Woundkeeping may consume/produce correspondence artifacts as an ordinary tool**;
17. keep Preserve free of hidden/domain-specific post-processing — **reconciled in `storage-and-execution-view-semantics.md` and `technical-spec.md`; derived analysis is explicit workflow computation**;
18. reserve graduated network authority as a structured future effect extent rather than treating today's Boolean `network` capability as final semantics — **reconciled in `effect-authority-semantics.md`, `technical-spec.md`, and `DEFERRED.md`; exact syntax/mechanism remain open**;
19. treat SHI-S2 as an implementation wound to be measured before repair — **reconciled in `execution-sandbox-isolation.md`, `architecture-test-contract-assessment.md`, `DEFERRED.md`, and the exploit/hardening plan**.

---

# C. Remaining durable-schema blockers

The following must be resolved before the durable persistence schema is frozen:

1. mapped item identity, duplicate handling, ordering, and collection-result semantics;
2. gather/completion record and policies for failed/skipped/abandoned members;
3. concrete merge-safe lower-level identity, including continuation identity;
4. external-effect attempt, ambiguity, idempotency/dedupe, retry safety, and compensation records;
5. exact record/publication protocol and crash recovery boundaries;
6. ~~final durable vocabulary/records for substitution versus prior-evidence binding~~ — **discharged**: `ReuseDecision` is its own family, `ActivationResolution.basis` distinguishes an attempt from a substitution, and prior-evidence binding stays exactly where it was, on the `ResolvedInputSet`;
7. ~~effective activation envelope and activation-level comparability/reuse identity~~ — **discharged**: the reuse key names the envelope, the resolved inputs, the declared result contract, the Runtime's secret requirements, and the provider's own strong realization identity, and nothing else.

These are schema-shape blockers. They are not reasons to pull analytics, distributed orchestration, or domain ontology into the kernel.

Two negative conclusions are equally important for schema freeze: **do not add an `EscalationId`/escalation-specific record family**, because requests are ordinary typed workflow data plus gate history; and **do not add a generic source-region/sub-artifact identity family**, because semantic correspondence belongs to domain analyzers that can emit ordinary immutable artifacts.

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
3. **CollectionResult** as an immutable recorded runtime value used for expansion.
4. **CollectionItem / MappedItem** occurrence identity, optional key, content digest, ordinal/order metadata, and canonicalization semantics.
5. **ExpansionInstance** linking graph instance, site, causal visit, collection, policy, continuation, cardinality, and record state.
6. **ExpansionMembership** mapping each item occurrence to a semantic activation.
7. **Gather / CompletionManifest** containing expected membership, per-item resolution, completeness, and zero-member semantics.
8. **ActivationResolution** as an authoritative semantic resolution distinct from process exit.
9. **AttemptLifecycle** phases sufficient to distinguish process, contract, object durability, publication, and resolution.
10. **ArtifactPublicationRecord** or equivalent transaction identity.
11. **EffectAttempt / EffectObservation** with ambiguity, retry-safety, idempotency/dedupe, and compensation metadata.
12. **ReuseDecision** separate from **PriorEvidenceBinding**.
13. **EffectiveActivationEnvelope** for bindings, visibility, capabilities, resources, and relevant runtime/tool/environment identity.
14. **DefinitionMigration / Fork** record.
15. **ExecutionContinuation** branch/ancestry identity for divergent resume.
16. **Activation-level comparison/reuse fingerprint versioning** where graph-level identity is insufficient.

These are in addition to the existing freeze blockers around merge-safe lower-level IDs, timing semantics, actor/origin versus executor identity, decentralized reclamation/tombstones, and canonical encoding/digest agility.

The delta is intentionally **not** extended with an escalation identity/record family or with source-span/symbol correspondence records. The former composes from ordinary typed result/output-policy/Vigil records; the latter is higher-level derived analysis.

---

# F. Reference Ritual delta

The Reference Ritual / conformance suite should be expanded with fixtures that force the architecture to answer the difficult cases before implementation accidentally chooses semantics:

1. adaptive finite map from runtime collection;
2. stable-key map with reorder and duplicate content;
3. hybrid semantic + deterministic decomposition;
4. scoped visibility miss;
5. partial mapped contract failure;
6. map + interruption + resume;
7. expansion crash matrix around collection and membership record;
8. deterministic collection producer exact reuse;
9. stochastic collection producer fresh rerun;
10. mixed per-item child reuse;
11. map inside bounded recurrence;
12. ambiguous external effect with automatic retry forbidden;
13. explicit idempotency key permitting effect retry;
14. activation publication crash after CAS durability but before authoritative metadata record;
15. definition migration with partially completed expansion;
16. divergent continuation from the same unfinished graph frontier;
17. copied observation identity versus independent comparable execution.

These fixtures should be treated as executable architecture tests, not merely examples.

The 17-item list above remains the historical Reference Ritual architecture-test backlog produced by this freeze. [`architecture-test-contract-assessment.md`](architecture-test-contract-assessment.md) now owns the current cross-document assessment of what evidence class each architecture claim requires, what executable evidence exists, and which post-freeze obligations (including the immutable STDIO boundary and bounded-Waking resource ceilings) have joined that backlog. It does not replace the specialist semantic documents that define the expected outcomes.

SHI-S2 is one such post-freeze implementation-evidence obligation. The accepted sequence is deliberately two-stage: first run an unmodified real-helper/kernel specimen that attempts to substitute a forbidden object between authorization and bind, preserving either a reproducible breach or an environment-qualified negative result; then add a deterministic inspect→swap→bind challenge and require descriptor-anchored hardening to make that exact challenge fail closed. The synthetic challenge proves the regression stays fixed; it does not substitute for measuring the original wound.

---

# G. Documentation reconciliation status

The original review produced a bounded reconciliation plan. That plan is retained here as provenance, but its “future work” wording is no longer the current source of truth.

Current status:

- `docs/control-execution-semantics.md` contains the declared-structure / runtime-mapped-multiplicity boundary and remains the normative control-semantics source.
- `docs/persistence-schema-freeze-requirements.md` explicitly reserves mapped expansion/gather and lower-level record questions as schema blockers.
- `docs/technical-spec.md` has been reconciled to the EAGE framing, repository authority, declared mapped multiplicity, state-view law, generic request/Vigil composition, and the non-goal of assigning semantic identity inside arbitrary artifacts.
- `docs/control-execution-semantics.md` and `docs/roadmap.md` no longer reserve a privileged escalation path; requests are ordinary typed workflow data and a Vigil only selects declared continuations.
- `docs/persistence-schema-freeze-requirements.md` explicitly records that no `EscalationId` or escalation-specific durable record family is required.
- `docs/execution-sandbox-isolation.md`, `docs/architecture-test-contract-assessment.md`, `DEFERRED.md`, and the SHI-S2 agent plan preserve the exploit-first real-helper measurement and deterministic descriptor-anchored regression obligation.
- README architecture-law wording has been reconciled to the same boundary.
- the failure-matrix and research artifacts remain evidence for the architectural trade-offs rather than independent runtime semantics.
- this synthesis remains the decision record explaining **why** the static-topology rule was changed and which questions still block durable schema freeze.

Other specialist documents should continue to be reconciled when their local wording is found to conflict with the normative semantic documents; they should not be mass-rewritten merely to erase the history of the architecture review.

---

# Freeze verdict

GIWRI's architecture is viable enough to proceed toward implementation.

The former absolute static-topology problem is **resolved at the architecture level**: GIWRI freezes around **declared structure with runtime-instantiated finite mapped activations**, not around either extreme of fully enumerated pre-runtime topology or arbitrary runtime graph mutation.

A static-only executable bootstrap can begin before every richer control feature exists. The **durable persistence schema should not yet be frozen**, because mapped occurrence/gather identity and the remaining record/effect/envelope/identity record questions above still require concrete resolution.

The resulting boundary is coherent: a generic execution kernel can run mixed deterministic and non-deterministic workflows, preserve the causal structure of declared dynamic mapped work, resume from authoritative facts, explain its decisions, and expose enough immutable evidence for empirical agentic graph engineering without turning the kernel itself into an experimental-analysis framework.