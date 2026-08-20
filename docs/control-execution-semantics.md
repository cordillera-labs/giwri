# Control and execution semantic commitments

This document records semantic decisions that should survive independent of the eventual Ritual authoring syntax. It is intentionally **pre-format**: the field names and TOML representation remain open, but these behaviors should not be accidentally re-decided as surface-syntax questions later.

These commitments complement [`technical-spec.md`](technical-spec.md), [`roadmap.md`](roadmap.md), [`empirical-agentic-graph-engineering.md`](empirical-agentic-graph-engineering.md), [`workflow-definition-lineage.md`](workflow-definition-lineage.md), and [`decentralized-project-state.md`](decentralized-project-state.md).

## Boring execution kernel, rich immutable evidence

GIWRI's execution kernel should remain deliberately boring and independent of the higher-level machinery built around it.

The kernel is responsible for executing a pinned graph definition, resolving activations, assigning physical Wakings, enforcing declared execution/control semantics, managing private state and transactional publication, and committing authoritative execution facts. It should **not** know how to calculate path entropy, decide whether a retry budget is statistically justified, compare graph architectures, fit a simulator, or optimize a Ritual from historical evidence.

> **The kernel records facts. Higher layers interpret them.**

This separation is a defense against integration collapse. Analytics, process-mining, experiment comparison, workflow-definition lineage analysis, simulation, and later recommendation/optimization machinery should primarily consume immutable definition and execution history rather than insert cross-cutting policy into the scheduler.

The practical corollary is that the kernel should preserve **more typed evidence than minimal V1 immediately knows how to analyze**. Where practical, a graph instance and its activation/attempt history should retain or reference enough immutable information to reconstruct questions such as:

- which exact authored definition revision and elaborated static graph governed the run;
- which normalized execution configuration and policy values were effective;
- which declared inputs, bindings, resources, capabilities, effects, reuse policy, retry policy, and result contract applied;
- which activation, attempt/Waking, Servitor/runtime class, and parent/control identities were involved;
- when work became ready, queued, started, ended, committed, retried, reused, blocked, or abandoned;
- which structured outcome and failure class occurred;
- which declared artifacts or retained failure evidence were published;
- which resources and costs were requested and, where observable, consumed;
- which runtime/tool/model/environment identities were declared or safely observable;
- which fault campaign, treatment, or other execution overlay applied;
- which control edge was traversed and why.

These should be durable raw observations or references to durable snapshots. Derived quantities such as p90 latency, path density, retry marginal recovery, graph-importance scores, and simulation parameters should normally be recomputable and disposable.

> **Preserve observations; recompute interpretations.**

Detailed provenance must not become indiscriminate environment capture. Secrets, credentials, tokens, and sensitive values should remain outside retained plaintext snapshots; the engine should prefer stable references, redacted/typed metadata, explicit declarations, and narrowly justified observation over dumping process environments or host state wholesale.

A useful dependency rule is:

> **Facts may flow outward into analysis. Analytical authority must not silently flow back into historical execution.**

A later analyzer may recommend a new Ritual revision based on evidence, but that produces a new definition and a new experiment rather than mutating the meaning of already recorded execution.

## Static topology, dynamic traversal

A Ritual defines the complete graph of possible execution before runtime traversal begins.

- Artifact dependencies are static and acyclic.
- The later workflow-control graph may contain explicit bounded cycles.
- Produced data may select among declared paths, but it does not create new nodes or edges during execution.
- Configuration may elaborate repeated or parameterized structure into a complete graph before execution begins.

> **Configuration may elaborate the graph. Execution may only traverse it.**

The authored topology is therefore stable while the realized path may differ between graph instances because branches, retries, recurrence counts, outcomes, and reuse decisions differ.

This is both an inspectability rule and an empirical-research requirement: GIWRI should know the complete space of possible traversal before measuring which parts of that space were realized.

## Summons, activations, Wakings, retries, and revenance

A **Summon** is a declared node/action in a Ritual.

An **activation** is one semantic visit to a Summon within a realized graph instance.

A **Waking** occurs when a Servitor actually begins an execution attempt for an activation.

A **retry** is another Waking for the **same activation** after a retry-eligible prior attempt outcome. Retries are intended for transient or otherwise explicitly retryable failure and do not consume recurrence budget.

A **revenance** is a new semantic activation of a Summon after an earlier activation of that Summon because control flow has returned to it through the graph. Revenance is therefore a property of cyclic traversal, not of transient execution failure.

This makes declarations conceptually equivalent to:

```text
retries = 2
revenances = 3
```

unambiguous: an activation may receive up to two additional attempts for retryable failure, while the control graph may later visit the Summon up to three additional times according to its recurrence policy.

The operational distinction is important:

> **Retries execute again. Revenances revisit.**

A retry is another physical Waking of the same unresolved activation. Because retry exists specifically to attempt failed work again, a retry cannot be satisfied by exact substitution.

A revenance creates a new activation. That new activation undergoes ordinary reuse planning. If its effective inputs and reuse policy permit exact substitution, it may resolve from an earlier compatible committed result without a Servitor executing it again.

Conceptually:

```text
Summon A
  activation 1
    Waking 1 -> retryable failure
    Waking 2 -> success          # retry: physical execution required

... control returns to A ...

Summon A
  activation 2                   # revenance
    exact reuse                  # no Waking required
```

Therefore:

> **A retry is always a new Waking. A revenance may or may not create a Waking.**

The realized provenance graph remains acyclic because each activation and attempt has a distinct historical identity even when control revisits the same Summon.

## Execution identities are portable across replicas

Durable graph-instance, activation, Waking, and related observation identities must survive copying and merging project state between machines.

Machine-local database row numbers, insertion order, process IDs, scheduler sequence numbers, and similar implementation details may be useful metadata but must not be the sole identity of mergeable history.

If a recorded observation is copied to another replica and later merged back, it must still be recognizable as the **same observation** so replicated history is not double-counted. Independent new executions of the same Ritual revision must receive distinct identities and remain distinct observations.

This supports the decentralized project-state model in [`decentralized-project-state.md`](decentralized-project-state.md).

A harder case remains intentionally open: if the same unfinished graph instance is copied and independently resumed on two replicas, the resulting continuations must not be silently collapsed. The persisted model must be able to detect or represent divergent continuations.

## Reuse and prior evidence are separate questions

GIWRI must support deterministic and nondeterministic work without forcing both into one purity model.

Two primitive questions are independent:

1. **May a prior compatible result substitute for execution?**
2. **May prior results be exposed as evidence to a new execution?**

The first governs substitution. The second governs historical evidence available to the action.

Important combinations include:

### Exact substitution

A prior compatible result may satisfy a new activation without physical execution.

Typical examples include controlled compilation, immutable downloads, deterministic rendering, and other processes whose declared contract justifies exact reuse.

Exact substitution applies when planning a new activation, including a revenant activation. It does not apply to a retry, because a retry is another physical attempt to resolve an activation whose prior Waking failed.

### Always execute without prior evidence

Every semantic activation executes even when its declared inputs match an earlier activation, and prior attempts are not automatically exposed.

This supports independent stochastic replicates and repeated sampling where correlation through historical context is undesirable.

### Always execute with prior evidence

A new activation executes, but selected prior attempts or outcomes become declared evidence available to it.

A canonical agentic example is:

```text
same task + same source state + previous rejected attempt -> new agent attempt
```

The previous attempt does not substitute for execution; it becomes additional evidence informing the new execution.

The eventual schema may provide convenient compound modes, but the underlying semantics should preserve the separation between **substitution** and **evidence availability**.

## Execution failure, contract failure, and declared outcomes

Process exit status is not sufficient to define workflow success or failure.

GIWRI should distinguish at least three layers of outcome:

1. **Execution failure** — the action could not complete its execution contract: spawn failure, timeout, kill, resource exhaustion, infrastructure error, or similar.
2. **Contract failure** — the process ran, but required declared outputs or structured-result requirements were not satisfied: missing artifact, malformed JSON, invalid schema, missing field, and similar.
3. **Declared semantic outcome** — the process successfully produced a valid result whose meaning may be positive or negative: `accepted`, `rejected`, `invalid_candidate`, `score_below_threshold`, or another workflow-defined class.

A valid negative result is not necessarily a failed execution. An evaluator that successfully reports that a candidate is unacceptable may have performed its work correctly.

The generic engine should allow policy to map observed outcome classes to:

- retry eligibility;
- control edges;
- artifact/evidence retention;
- terminal graph state;
- attention or later human review.

GIWRI remains semantically opaque to domain meanings such as candidate, evaluator, or score.

## Success publication, failure evidence, and scratch are distinct

A successful activation and a failed attempt should not publish into one undifferentiated artifact namespace.

Successful declared outputs enter normal durable artifact lineage according to the action contract.

Failed attempts may preserve configurable evidence separately from successful lineage. Different failures have very different research and debugging value: a partial failed download may be worthless, while a rejected agent patch, transcript, evaluator report, or malformed generated asset may be valuable negative evidence.

Failure retention should therefore be configurable rather than one global keep/discard switch. The eventual policy may distinguish levels such as metadata only, selected declared outputs, or fuller attempt evidence, and may allow per-output choices.

Scratch remains private disposable activation state. Retained failure evidence is not scratch merely because the attempt failed.

> **Failure publication and success publication are distinct commitments.**

## Partial resume is wake-list reconstruction

Resume should not depend on retaining one live scheduler continuation.

Committed activation and attempt history is durable. If a long graph instance is interrupted, GIWRI replans against that history and reconstructs the set of unresolved activations that still require work.

For example:

```text
2000 planned activations
1173 durably resolved
827 unresolved
```

Restarting should preserve the 1,173 committed outcomes and construct a wake list for the unresolved remainder according to current graph-instance semantics.

A Servitor killed before transactional publication does not create ambiguous partial success. Its uncommitted execution state remains unresolved/residue rather than masquerading as a completed activation.

This behavior is especially important for large experimental fan-outs and long-running agentic studies.

A graph instance is pinned to the exact workflow-definition revision and canonical elaborated graph from which it was created. Editing the source Ritual does not silently change the meaning of `resume`; continuation under a newer definition is an explicit migration/fork into a new graph instance with preserved provenance. See [`workflow-definition-lineage.md`](workflow-definition-lineage.md).

## Fan-out cardinality is not a semantic resource limit

GIWRI should not impose a small arbitrary semantic ceiling on fan-out merely because a graph contains many nodes.

A Ritual may intentionally elaborate hundreds, thousands, or more independent activations for experiments, simulation, rendering, testing, or stochastic replication. Large graph cardinality is primarily an authoring and operational decision.

Execution concurrency is controlled separately by available compatible Servitors and declared resources/capabilities.

Conceptually:

```text
20,000 ready activations + 4 compatible Servitors -> at most 4 execute concurrently
```

Administrative safeguards may later impose planning-size, storage, cost, or resource ceilings, and GIWRI may warn about expensive plans. Those are operational controls rather than a claim that a wide graph is intrinsically invalid.

Graph scale and execution concurrency should remain distinct concepts.

## Vigils are dedicated control nodes

The initial human-in-the-loop model is a dedicated **Manual Gate** node whose suspended state is a **Vigil**.

A Vigil:

- does not run an arbitrary shell command while waiting;
- does not require a Servitor or child process to remain alive;
- durably records that graph progress requires structured human judgment;
- may present prior artifacts/evidence to the human;
- resolves by selecting or supplying one of the gate's declared control outcomes;
- is separate from notification delivery.

The Bell Tower may notify a person that a Vigil requires attention, but failure to deliver the notification must not change authoritative gate state.

This intentionally avoids making arbitrary interactive suspension of Claude Code, Codex, `pi`, shells, or other harnesses part of the core model. Such integrations require tool-specific adapters and are not necessary for the intended headless autonomous-node workflow model.

The basic control shape is:

```text
machine work -> Vigil -> declared human-selected branch -> machine work
```

## Fault campaigns are execution overlays

Fault injection should experiment on a Ritual without rewriting the Ritual definition itself.

Fault/intervention provenance is part of ordinary authoritative execution evidence whenever an intervention occurs. Injection itself is optional; recording an applied intervention is not.

Conceptually:

```text
Ritual + workload                       -> ordinary execution
Ritual + workload + fault campaign      -> faulted execution
```

Fault campaigns belong to execution configuration and provenance, not to the graph's ordinary functional definition. Generic run metadata may later group executions for engineering or research analysis, but descriptive metadata must not secretly alter execution or fault assignment.

### Initial fault-engine scope: Wakings

The first fault-engine version targets **physical Wakings only**.

This is deliberately narrower than a general facility for faulting arbitrary GIWRI state. Cache lookup bugs, incorrect reuse eligibility, CAS corruption, planner errors, scheduler loss, provenance corruption, and similar faults in GIWRI itself belong in GIWRI's own unit/property/fuzz/crash-injection infrastructure rather than ordinary Ritual fault campaigns.

Important requirements are:

- injected failures are distinguishable from organic failures;
- campaign identity and fault family are preserved in provenance;
- reuse planning occurs before Waking-scoped fault assignment;
- an Activation resolved by exact substitution has no Waking and therefore no Waking-scoped fault decision;
- a retry always creates another Waking and therefore another retry-coordinate fault decision;
- a revenance creates a new Activation, undergoes ordinary reuse planning, and receives a new revenance-coordinate fault decision only if it physically executes;
- destructive fault authority remains separate from normal workflow, invalidation, reclamation, and engine-private authority.

> **A Waking-scoped intervention must not determine whether its target Waking exists.**

A campaign must not calculate that a hypothetical Waking would fail and use that result to invalidate an otherwise-valid cache hit. If a future campaign deliberately needs to bypass exact substitution to exercise physical execution, that must be an explicit execution-overlay policy with separate provenance.

### Effective Waking fault locus

The deterministic fault locus is the complete effective execution envelope presented to the sandbox before the injected perturbation is applied.

The rule is:

> **If a declared or bound value changes what the Waking can observe, execute, access, produce, or is permitted to do, it participates in the fault locus.**

This includes, where applicable:

- executable/command and arguments;
- working-directory semantics;
- effective non-secret environment values that are part of the declared execution contract;
- exact semantic input/content identities;
- filesystem bindings, logical paths, binding modes, and visibility/access scopes;
- mapped-item bindings;
- output target definitions and structured output/result contracts;
- capabilities;
- network-access policy;
- effect permissions;
- resource limits/classes that affect the sandbox execution contract;
- declared runtime/tool/model identity where it is part of execution semantics;
- secret/credential identity or version references when semantically relevant, without persisting secret material itself;
- any future declared field that changes the effective sandbox environment.

Historical identity and descriptive metadata are not part of the locus merely because they identify the observation. `GraphInstanceId`, historical Activation/Waking IDs, executor/Servitor identity unless exposed to the sandbox, scheduler order, wall-clock time, run titles, tags, experiment/study/control/treatment labels, mnemonics, and unrelated graph structure must not perturb the deterministic assignment.

The fault engine should derive from the canonical effective execution-envelope representation used by planning/provenance rather than maintaining an unrelated approximation of execution semantics.

### Retry and revenance coordinates

Retry and revenance participate explicitly in deterministic fault derivation because they are semantic coordinates of deliberate repeated execution.

Conceptually, an otherwise identical execution envelope must distinguish:

```text
revenance=0 retry=0
revenance=0 retry=1
revenance=0 retry=2
revenance=1 retry=0
revenance=1 retry=1
revenance=2 retry=0
```

A retry and revenance coordinate must not alias merely because both could be described informally as the second execution of a Summon.

For a revenant Activation resolved by exact substitution, no Waking exists and therefore no Waking-level retry coordinate or fault decision exists.

### Schedule- and topology-independent reproducible randomness

A seeded randomized campaign must not depend on the incidental order in which Servitors happen to acquire work, a mutable global PRNG stream, or a graph-order/global counter.

Global counters are insufficient because inserting or deleting unrelated graph structure can renumber later draws.

The architectural requirement is:

> **Fault randomness is addressable, not consumptive.**

A conceptual deterministic address includes:

```text
root seed
+ random-derivation / PRNG algorithm version
+ fault-policy revision
+ fault-family domain
+ effective Waking execution-envelope digest
+ revenance coordinate
+ retry coordinate
```

The implementation may use a PRF, keyed hash, counter-based generator addressed independently per semantic locus, or another construction that satisfies these invariants. No particular cryptographic primitive is required by this document.

Changing `--jobs`, scheduler interleaving, worker speed, GraphInstance identity, arbitrary metadata, or unrelated graph structure must not silently change a fault decision at an otherwise unchanged semantic Waking locus.

Different fault families/decision kinds must be domain-separated so introducing a new fault family does not shift random decisions for existing families.

Mapped work must ultimately use stable mapped semantic occurrence/binding identity rather than mapped ordinal alone; exact duplicate/reorder rules remain coupled to the separately reopened mapped-item identity design.

### Fault provenance

For every injected Waking fault, authoritative evidence must preserve or reference enough typed information to explain and reproduce the assignment:

- fault campaign/configuration identity;
- fault-policy revision;
- fault family/domain;
- root seed;
- PRNG/random-derivation algorithm and version;
- effective Waking execution-envelope digest plus canonicalization/version domain;
- retry coordinate;
- revenance coordinate;
- realized intervention decision/parameters;
- injected-versus-organic classification;
- historical Waking identity to which the intervention was applied.

The realized intervention is historical truth. Future GIWRI versions must not need to replay an obsolete random-derivation implementation merely to determine what occurred.

The full normative requirements and architecture fixtures are in [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md).

## What remains intentionally open

These commitments do **not** freeze:

- Ritual TOML field names or table structure;
- the exact structured-result schema;
- the exact vocabulary or granularity of retention policies;
- the exact API for exposing prior evidence;
- graph-elaboration syntax;
- fan-out shorthand syntax;
- simulator implementation;
- the concrete V1 fault-family taxonomy;
- the exact keyed-random implementation/primitive provided it satisfies the normative invariants;
- exact workflow-definition history storage format and entity-lineage authoring mechanism;
- exact project-state replication/transport protocol and divergent-continuation resolution mechanism;
- later richer interactive-agent adapters.

Those should be informed by the comparative literature review, reference workflow problems, and implementation experience.

The important boundary is that syntax should encode these semantics rather than accidentally determine them.