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

A revenant activation does **not** necessarily require a Waking. If its effective inputs and reuse policy permit exact substitution, the new activation may resolve from an earlier compatible committed result without a Servitor executing it again.

Conceptually:

```text
Summon A
  activation 1
    Waking 1 -> retryable failure
    Waking 2 -> success

... control returns to A ...

Summon A
  activation 2        <- revenance
    exact reuse        <- no Waking required
```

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

Conceptually:

```text
Ritual + workload                      -> control cohort
Ritual + same workload + fault campaign -> treatment cohort
```

Fault campaigns belong to execution/treatment configuration and provenance, not to the graph's ordinary functional definition.

Important requirements include:

- injected failures are distinguishable from organic failures;
- campaign identity and fault family are preserved in provenance;
- ordinary exact reuse must not silently erase an intervention that requires execution under faulted conditions;
- destructive fault authority remains separate from normal workflow, invalidation, reclamation, and engine-private authority;
- fault targeting can operate at different semantic scopes, including individual attempt/Waking, activation, or Summon where justified.

### Schedule-independent reproducible randomness

A seeded randomized campaign must not depend on the incidental order in which Servitors happen to acquire work.

Intervention assignment should be derived from stable semantic identity and campaign seed, conceptually from inputs such as:

```text
campaign seed
+ graph instance / treatment identity
+ Summon identity
+ activation identity or ordinal
+ attempt ordinal
+ fault family
```

Changing `--jobs`, scheduler interleaving, or worker speed should therefore not silently select a different treatment cohort when the campaign definition is otherwise unchanged.

## What remains intentionally open

These commitments do **not** freeze:

- Ritual TOML field names or table structure;
- the exact structured-result schema;
- the exact vocabulary or granularity of retention policies;
- the exact API for exposing prior evidence;
- graph-elaboration syntax;
- fan-out shorthand syntax;
- simulator implementation;
- fault-family taxonomy;
- exact workflow-definition history storage format and entity-lineage authoring mechanism;
- exact project-state replication/transport protocol and divergent-continuation resolution mechanism;
- later richer interactive-agent adapters.

Those should be informed by the comparative literature review, reference workflow problems, and implementation experience.

The important boundary is that syntax should encode these semantics rather than accidentally determine them.