# Causal history and convergence semantics

**Status:** accepted cross-cutting architecture semantics as of 2026-09-04  
**Scope:** authoritative historical facts, causal order, replica convergence, concurrency, derived projections, and the distributed-systems vocabulary used to state and test those properties  
**Non-goal:** replacing the specialist semantics that define individual record families, execution behavior, storage durability, lineage selection, or lifecycle operations

GIWRI's history model has accumulated the same design decision in several domains: preserve immutable facts, represent causal relationships explicitly, allow independently advancing replicas to accumulate legitimate concurrent history, and derive mutable-looking state from that history rather than overwriting old facts.

This document names that model directly using conventional distributed-systems terminology.

The central formulation is:

> **GIWRI's durable authority is an immutable causal fact graph. Authoritative history converges by identity-preserving union of compatible facts; causality is a partial order defined by explicit relationships, not by wall-clock, UUID, insertion, scheduler, or merge order.**

This formulation does not introduce a new persisted "fact graph" object. It is the cross-cutting model already formed by typed authoritative records, immutable semantic values, and the explicit references between them.

It also does not mean that every GIWRI subsystem is a CRDT, that every derived view is monotone, or that all concurrent claims can be resolved without explicit authority. The useful distinction is between a **monotonically accumulated fact substrate** and the sometimes non-monotone **projections and decisions** derived from it.

---

## 1. Authoritative history is an immutable fact graph, not a global ordered log

GIWRI does not have one authoritative total order of everything that happened.

Durable authority is composed from:

- immutable semantic values identified by versioned content-derived identity where equality is semantic;
- independently created typed historical observations with stable globally portable identity;
- explicit relationships between those observations and values, including ancestry, dataflow, continuation, expansion membership, attempt/result basis, observed frontiers, and selection/reconciliation relationships.

Conceptually:

```text
immutable values <---- authoritative observations
       ^                       |
       |                       |
       +------ explicit -------+
              references
```

The resulting structure is a graph of facts. Some domains are naturally DAGs; some projections name maintained lineages through a larger ancestry graph; recurrence creates fresh historical identities so realized causal history remains acyclic even when authored control revisits a Summon.

A log-shaped index, chronological display, storage table, or append-friendly physical representation may be useful. None becomes the semantic source of truth merely because it imposes an order.

> **The fact graph is authoritative; ordered logs are projections or physical representations unless a specialist semantic document explicitly defines an ordered object.**

This is why GIWRI can remain local-first and tolerate offline execution: two replicas do not need to agree on one insertion position before recording truthful independent observations.

---

## 2. Identity compatibility is the precondition for ordinary convergence

For convergence purposes, model authoritative observation history conceptually as a partial mapping:

```text
H : RecordId -> canonical RecordBody
```

or equivalently to the canonical body digest once the body is available and verified.

Two histories are **identity-compatible** when every observation identity they share names the same canonical record body.

For immutable content, the analogous law is already content-addressed: the same semantic content identity must verify to the same canonical bytes/value under its identity domain.

If two replicas present:

```text
RecordId O17 -> body A
RecordId O17 -> body A
```

that is copied history and should reconverge to one logical observation.

If they present:

```text
RecordId O17 -> body A
RecordId O17 -> body B
```

where `A != B`, that is **not concurrency** and must not be preserved as two legitimate rival observations under one identity. It is an identity/integrity violation and ordinary history convergence fails closed.

Legitimate concurrency uses distinct independently created observation identities.

---

## 3. Compatible history has a union-like join

For identity-compatible authoritative histories, the logical convergence operation is identity-preserving union:

```text
H1 join H2 = H1 union H2
```

The join must satisfy the familiar convergence laws:

```text
H1 join H2 = H2 join H1                         # commutative

(H1 join H2) join H3
    = H1 join (H2 join H3)                     # associative

H join H = H                                   # idempotent
```

These laws are about which authoritative facts exist after convergence. They do not require every **projection** over those facts to have one conflict-free value.

Consequences include:

- importing copied history repeatedly does not multiply observations;
- merge direction cannot decide historical truth;
- replica arrival order cannot make one legitimate independent observation disappear;
- no last-writer-wins rule is allowed to collapse concurrent authority merely because one timestamp, UUID, row, or network message appears later;
- histories that contain the same compatible fact closure must yield the same deterministic derived projection when evaluated under the same projection semantics.

A merge can therefore reveal a conflict that neither isolated replica could see. The fact join still converged correctly.

---

## 4. Causality is an explicit partial order

Let `a -> b` mean that an authoritative relationship explicitly states that `b` is causally downstream of, depends on, continues from, or was created with knowledge of `a` in the sense defined by the owning record family.

Examples include relationships such as:

- RitualRevision parent ancestry;
- project-state parent ancestry;
- ExecutionContinuation parent/frontier relationships;
- expansion instance -> occurrence -> Activation creation;
- Activation -> Waking attempt;
- Waking/result basis -> ActivationResolution;
- immutable producer result -> consumer ResolvedInputSet;
- a Promotion/Advance observed frontier -> the resulting selection claim;
- explicit reconciliation facts -> the rival claims they acknowledge.

The transitive closure of those explicit causal relationships defines GIWRI's **happens-before** relation, written here as `a ≺ b`.

For well-formed authoritative history:

- `≺` is irreflexive;
- `≺` is transitive;
- no timestamp comparison creates an edge;
- no UUID ordering creates an edge;
- no scheduler order creates an edge;
- no database insertion or merge order creates an edge.

Two observations are **concurrent** when neither happens before the other:

```text
concurrent(a, b)
    iff not (a ≺ b)
    and not (b ≺ a)
```

Concurrency is therefore a statement about missing causal order, not about equal or close timestamps.

> **Later in wall-clock time is not later in causal history.**

GIWRI does not currently need a Lamport-clock scalar, vector clock, hybrid logical clock, or TrueTime-style interval to define this relation. Such metadata may later accelerate synchronization, indexing, or analysis, but it must remain an optimization/evidence layer unless a separately frozen semantic need appears. It may not replace explicit causal relationships.

---

## 5. Fact accumulation is monotone; derived interpretation need not be

Under ordinary compatible recording and convergence, authoritative fact existence is monotone:

```text
H subset H'
    => every fact in H still exists in H'
```

Recording a new truth does not rewrite an earlier truthful observation into having never existed.

This does **not** imply that every answer derived from partial history remains the same when more history arrives.

For example:

```text
one known Bloodline advance
    -> projection may be RESOLVED

later convergence reveals concurrent rival advance
    -> projection becomes DIVERGED
```

or:

```text
known Promotion
    -> lineage appears ACTIVE

later convergence reveals concurrent Interment
    -> lifecycle projection becomes AMBIGUOUS
```

Nothing was retracted. More facts changed what can safely be concluded.

The architecture law is therefore:

> **Facts accumulate monotonically; projections may become less resolved as knowledge grows.**

This is why GIWRI should not casually describe the whole system as "a CRDT." The immutable identity-compatible fact substrate has CRDT-like set-union convergence properties, and some individual relation sets may form straightforward join-semilattices. Other domains deliberately preserve rival claims and require explicit reconciliation or selection before a single resolved projection exists.

The CALM principle is useful as a **design heuristic**: monotone conclusions are candidates for coordination-free local derivation, while non-monotone choices deserve an explicit authority/reconciliation boundary. GIWRI does not claim formal application of the CALM theorem until the relevant logic is modeled precisely enough to support that claim.

---

## 6. Conflict, divergence, corruption, and reconciliation are different

The fact model distinguishes several cases that must not collapse into one generic "conflict."

### 6.1 Integrity/identity conflict

One stable identity is presented with two different canonical bodies, or content fails its claimed digest.

This is corruption, forgery, or identity inconsistency. Fail closed.

### 6.2 Legitimate causal divergence

Distinct observations descend independently from a common observed frontier.

Both are truthful history. Preserve both.

Examples include sibling ExecutionContinuations and concurrent Bloodline Advances.

### 6.3 Derived semantic ambiguity

The combined facts do not justify one resolved answer under the specialist projection semantics.

Examples include Interment concurrent with unaware Promotion, or rival terminal claims in a record family that permits their independent creation but refuses to choose between them.

Preserve the facts and surface the ambiguity.

### 6.4 Explicit reconciliation/selection

An authorized operation observes the relevant rival frontier and records a new fact selecting, reconciling, resurrecting, splitting, or otherwise resolving the domain-specific ambiguity.

Resolution is additional history:

```text
rival facts
    + explicit reconciliation fact
    -> resolved projection
```

It does not delete the rival facts that made reconciliation necessary.

---

## 7. "Current state" is a projection unless a specialist contract says otherwise

Many operationally useful GIWRI values are derived views over authoritative history:

- the runnable frontier of an interrupted GraphInstance;
- unresolved/eligible work;
- the current resolved Scion or rival Scion claimants of a Bloodline;
- active/interred/diverged/ambiguous lineage interpretation;
- `--why` causal explanations;
- EAGE cohort membership and longitudinal metrics;
- indexes and search structures;
- materialized private execution trees;
- mutable external project-root projections;
- storage telemetry and analytical summaries.

The general law is:

> **Views are projections over authoritative immutable history; the view is not the history.**

A derived cache or materialized view may be deleted and rebuilt. If rebuilding it from the same authoritative fact closure under the same versioned projection semantics yields a different semantic answer, either the projection is nondeterministic or some unacknowledged authority leaked into it.

This is the GIWRI analogue of event-sourced systems that rebuild state from retained history, except GIWRI's authoritative history is a **causal partially ordered fact graph**, not one global append-only event sequence.

---

## 8. Consistency promises differ by subsystem

GIWRI should name the consistency property it actually needs rather than implying one global consistency model.

| Surface | Required architectural property |
| --- | --- |
| Local RecordRegistry admission | transactional/atomic admission and durability as defined by the registry contract; no claim of one globally linearizable project history |
| Immutable content/CAS identity | content immutability, domain-separated identity, verification, and convergence of equal content |
| Replicated authoritative observations | eventual convergence by identity-preserving compatible union |
| Causally dependent execution | inputs and control derive from explicit causal predecessors/frontiers, never ambient "latest" state |
| Concurrent lineage/selection claims | preserve multiple legitimate claims; no last-writer-wins collapse |
| Reconciliation/Promotion/Vigil decisions | explicit authority creates new historical facts; decision does not mutate prior history |
| Mutable project filesystem | external mutable projection crossed explicitly through Capture/Publish; not replicated historical truth |
| Provider caches and physical residency | executor/store-local physical state unless a separate retention/placement contract says otherwise |
| Analytical statistics and indexes | derived, versioned where meaning matters, invalidatable and rebuildable from authoritative evidence |
| Exact-reuse key→source lookup | a projection over the fact graph; never stored, never merged, never authority — losing it costs a scan and never an answer |

This vocabulary intentionally avoids claiming stronger properties than the system needs. In particular, "local transactional admission" is not a statement that all distributed GIWRI operations are serializable or linearizable.

---

## 9. GIWRI does not require global consensus on historical truth

Consensus is useful when a system must choose one decision among competing proposals.

GIWRI's ordinary historical convergence problem is different: if two offline replicas independently performed real work, **both observations happened**. A consensus protocol that selected one and discarded the other would destroy evidence.

Therefore GIWRI does not seek global consensus over ordinary history.

Where one semantic choice really is required, the architecture makes that choice explicit:

```text
candidate evidence / recommendation
        !=
Promotion / Advance / Vigil / reconciliation authority
```

A future highly available implementation of one selection authority might internally use Raft, Paxos, leases, or another coordination protocol. That would implement that authority boundary; it would not redefine GIWRI history as a globally consensual log.

---

## 10. Scheduler order is not workflow meaning

GIWRI separates semantic graph structure from physical execution strategy.

A scheduler decides **when and where** eligible work is attempted. It does not decide:

- which executable definitions exist;
- which control/dataflow relations are legal;
- which immutable values an Activation resolves as semantic inputs;
- whether one Activation is a retry or a revenant visit;
- which facts existed before the Waking's authority boundary;
- which concurrent historical observation should "win."

Serial local execution, bounded parallel local execution, work stealing, or future remote Servitor scheduling may produce different physical timing and—where workloads are stochastic or depend on external state—different observations. Those differences are retained as execution evidence. They do not authorize the scheduler to change the pinned Ritual's semantic topology or rewrite causal history.

> **Scheduling changes physical realization, not declared workflow meaning.**

---

## 11. Ambiguous effects are not repaired by claiming generic exactly-once execution

Distributed execution cannot infer that an external effect did or did not occur merely from a missing response.

GIWRI therefore preserves the distinction between:

- Waking/attempt identity;
- external-effect authority;
- observed result/effect evidence;
- effect-specific idempotency or deduplication identity where a typed interface provides one;
- ambiguous outcome requiring refusal, explicit retry policy, reconciliation, or compensation.

The generic engine must not claim "exactly once" physical execution or effect merely because it can deduplicate history records.

> **Exactly-once record identity is not exactly-once external effect.**

This remains governed in detail by `effect-ambiguity-and-retry-semantics.md` and future typed effect-interface contracts.

---

## 12. Architecture-test and proof obligations

The causal/convergence model is valuable because it turns distributed-history prose into algebraic and model-checkable obligations.

### 12.1 Merge algebra

For arbitrary identity-compatible histories:

```text
join(A, B) == join(B, A)
join(join(A, B), C) == join(A, join(B, C))
join(A, A) == A
```

In addition:

- arbitrary import/ingestion permutation yields the same authoritative fact closure;
- copied observations are counted once by identity;
- distinct concurrent observations survive;
- same-identity/different-body input fails as integrity error rather than becoming concurrency;
- changing wall-clock timestamps or input order cannot resolve rival causal claims.

### 12.2 Causal order

Executable/model fixtures should establish:

- realized causal history is acyclic;
- recurrence creates new historical identities rather than a causal cycle;
- explicit ancestor/predecessor edges imply happens-before;
- concurrent observations remain incomparable;
- timestamp, UUID, scheduler, storage, and merge ordering cannot create causality;
- an Activation's semantic inputs come from its declared resolved causal context, not from unrelated facts merely present in the repository.

### 12.3 Projection determinism

Given the same authoritative fact closure and the same projection/schema version:

- `--why`, runnable-frontier reconstruction, lineage claimants, and other deterministic historical projections produce the same answer independent of ingestion order;
- newly learned concurrent facts may make a projection divergent/ambiguous, but cannot erase the underlying earlier fact;
- explicit reconciliation converges to the same projection on replicas once the reconciliation fact itself has converged.

### 12.5 Exact-reuse substitution, and why it is not an identity conflict

**[Stated 2026-09-05]** An exact-reuse key is a digest over an Activation's process-visible execution contract. It is a **claim about a program**, not a record identity, and the distinction decides how two disagreeing sources are treated.

The same-identity/different-body law says one durable identity may never name two bodies, because that is a rival account of one fact. It does **not** apply here. Two Wakings recording one key are two independently created facts with two `UUIDv7` identities, each naming exactly one body. If the resolutions they support hold different values, nothing has been forged: an author asserted determinism, the world disagreed, and both observations are true. So the engine keeps every one of them. It records `witnesses: N` — the number of **distinct slot-value vectors** among eligible sources, with record identity, Activation and basis excluded from the comparison because each of those is per-Activation-unique — and `--why` renders the count. A count above one is recorded evidence that an `exact` assertion was false.

Selecting one of them is a **substitution projection**, not a lineage selection claim. Section 6's preserve-rival-claims rule governs which lineage or state a project *is on*, and substitution decides nothing of the kind: it decides only whether one Activation must run. The selection therefore needs no explicit reconciliation authority, and it creates no new claim about ancestry.

The selection rule satisfies §12.3 determinism directly: the source whose record identity spells lowest in the one canonical `kind:uuid` spelling wins. That is the same lexicographic order the registry already enumerates in, so no second ordering notion enters the model. It is arbitrary and deterministic and is explicitly **not** a chronology — record identity derives no order, and §5's rejection of wall-clock ordering is untouched. Consequently the answer is independent of ingestion order, of which replica's history arrived first, and of insertion order within a store.

The lookup itself is likewise a projection in the §7 sense: it is computed by scanning the recorded fact families the local store holds, is never written down, and is rebuilt identically from any identity-compatible history that contains the same facts. Whichever histories a store holds is a policy of that store; the key names no project.

### 12.4 Refinement path toward formal verification

No formal-method tool is frozen. A useful progression is:

```text
normative algebra
    -> property-based tests over arbitrary histories
    -> small executable reference state model
    -> state-machine / model-checking exploration
    -> selected machine-checked invariants
    -> implementation refinement checks against Rust
```

The best early formal targets are the small distributed state core—identity compatibility, causal edges, history join, continuation divergence, lineage rival claims, reconciliation, and deterministic projections—not the entire process sandbox or operating-system execution layer.

A later proof-oriented implementation may use TLA+, Alloy, Lean, Verus, Creusot, Kani, or another appropriate system. Tool choice is secondary to first freezing a small abstract model whose invariants are worth proving.

The intended engineering criterion is:

> **The Rust implementation should eventually be testable—and where valuable provable—as a refinement of the causal-history model, rather than allowing implementation data structures to define the semantics by accident.**

---

## 13. Relationship to existing GIWRI documents

This document centralizes cross-cutting terminology; specialist documents remain authoritative for domain behavior.

- `execution-identity-and-environment.md` owns observation/content identity classes and the UUIDv7 law.
- `observation-timing-semantics.md` owns chronology and elapsed-time evidence.
- `decentralized-project-state.md` owns local-first project replication and evidence convergence.
- `workflow-definition-lineage.md`, `bloodline-advancement-semantics.md`, and `project-state-lineage-and-selection.md` own definition/project ancestry and selection.
- `definition-bundling-and-continuation-semantics.md` owns ExecutionContinuation ancestry and restart/divergence.
- `interment-resurrection-convergence.md` owns lifecycle concurrency and reconciliation.
- `control-execution-semantics.md` and `state-transition-and-dataflow-semantics.md` own execution/dataflow causality.
- `record-registry-semantics.md` and the storage/durability documents own local record admission and persistence guarantees.
- `effect-ambiguity-and-retry-semantics.md` owns ambiguous physical attempts/effects and retry safety.

If a specialist document defines a stronger or narrower invariant for its domain, that domain-specific rule wins. This document's role is to make the common distributed-systems foundation explicit so those rules can share vocabulary, conformance properties, and eventually formal models.
