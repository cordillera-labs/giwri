# Definition bundling and continuation semantics

**Status:** normative architecture companion for the technical specification  
**Scope:** physical authoring layout, fault-overlay and run-metadata identity, deferred imports, and execution-continuation semantics.

This document freezes semantic boundaries that must survive future syntax and persistence choices. It deliberately does **not** freeze the eventual Ritual DSL, import syntax, research-tool manifest format, or concrete database layout.

The two central rules are:

> **Physical co-location does not imply semantic co-identity.**

and:

> **Resume continues one pinned GraphInstance from an exact recorded frontier; it does not silently redefine the run.**

---

## 1. One physical V1 document, several semantic objects

For the first implementation, GIWRI should prefer one root execution-definition document rather than implementing a general import/module system before its real authoring requirements are known.

That physical document may contain several logically distinct domains:

```text
GIWRI root execution document

  functional Ritual definition
      Summons
      bindings
      capabilities
      outputs/results
      resources
      reuse/retry/control policy
      ...

  optional fault overlay
      root seed
      random-derivation algorithm/version
      fault rules
      probabilities/parameters
      targets
      ...

  optional generic run metadata
      namespaced descriptive fields
      labels
      external research references
      annotations
      ...
```

These domains are parsed and normalized separately even when authored inline in one file.

The architectural invariant is:

> **Ritual definition, fault-overlay configuration, and descriptive run metadata are distinct semantic objects even when authored in one physical document.**

Changing one domain must not silently change the semantic identity of another merely because both were written in the same source file.

In particular, descriptive metadata must not affect the Ritual revision, exact-reuse identity, effective Waking envelope, or fault-randomization locus unless a value is explicitly promoted into the corresponding execution-semantic configuration.

---

## 2. Functional Ritual definitions and fault overlays have separate identity

A fault campaign is an execution overlay, not a mutation of the ordinary functional Ritual definition.

Changing a fault probability, root seed, target rule, or fault-family parameter therefore does not create a new conceptual version of the workflow itself.

Conceptually, a GraphInstance pins distinct normalized objects such as:

```text
GraphInstance
    RitualRevision
    FaultOverlayRevision?      # absent for an unfaulted run
    RunMetadataSnapshot?       # descriptive only
    other pinned execution configuration
```

The exact persisted record names remain open, but the identity separation is normative.

A fault overlay must have immutable normalized identity sufficient to explain which intervention configuration governed a historical run. The GraphInstance must preserve or reference that exact normalized overlay together with the fault provenance required by [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md).

The root seed and random-derivation algorithm/version belong to the execution-affecting fault overlay. Arbitrary research labels, titles, study names, or descriptive annotations do not.

---

## 3. Generic run metadata is descriptive, not executable

GIWRI should support immutable, filterable, namespaced metadata associated with a GraphInstance or launch request.

The kernel does not need a design-of-experiments ontology. Concepts such as control group, treatment arm, blocking, factorial design, replicate plan, stopping rule, assignment probability, or power analysis belong to higher-level research tooling unless a concrete execution requirement later proves otherwise.

A research harness may attach metadata such as:

```text
study = "retry-value-paper"
condition = "retry-2"
replicate = "17"
workload_group = "medium-repository"
manifest_digest = "..."
```

GIWRI records those fields as descriptive evidence that can later be filtered or joined with external research artifacts.

The hard boundary is:

> **Metadata may describe why an execution was requested. It may not secretly determine how that execution behaves.**

If a value changes execution, it must also exist in the appropriate execution-semantic object. For example, if a research condition varies `retry_budget`, the actual retry budget must be present in the pinned executable configuration; a metadata field such as `condition = "retry-2"` is not sufficient.

Consequently:

- generic metadata does not participate in exact-reuse identity merely because it is attached to the run;
- generic metadata does not participate in the effective Waking execution envelope unless explicitly exposed to the sandbox;
- generic metadata does not participate in deterministic fault-randomization addressing;
- changing only metadata must not perturb execution.

A higher-level research system may maintain its own immutable study or campaign manifest and attach a digest/reference plus convenient filter fields to GIWRI runs. GIWRI need not understand the manifest's experimental meaning.

---

## 4. Multi-file authoring is deferred, not forbidden

The first multi-file form is a parent Ritual with Alcoves composed with the imported Rituals that fill them ([`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md); [`authored-surface-schema.md`](authored-surface-schema.md) § *Alcoves and imported Rituals*). Each component stays its own document with its own identity; the rest of this section remains deferred.

Complex workflows may eventually benefit from physically separate files such as:

```text
ritual.giwri
faults.giwri
research-metadata.giwri
```

while simple experiments may be easier to maintain as one self-contained document.

GIWRI should therefore reserve the ability to support both forms, but V1 does not need imports or cross-file authoring.

The future semantic requirement is:

> **Equivalent inline and split-file authoring must resolve to the same normalized semantic objects.**

Semantic identity is therefore a property of the resolved normalized Ritual, fault overlay, and metadata objects, not the number, names, or layout of files used to author them.

A future import/module system will need at least:

- deterministic resolution rules;
- import-cycle detection;
- cross-file validation;
- source-origin and diagnostic spans that identify the responsible file;
- preservation of the exact authored source set needed to reconstruct historical definitions;
- validation that references across files resolve against the same normalized execution bundle;
- explicit behavior for missing, duplicate, or conflicting imported definitions.

Those are authoring/compiler concerns and are deferred until real workflows establish the required ergonomics.

For V1, a single root document avoids prematurely freezing import paths, package semantics, module namespaces, or cross-file merge behavior.

---

## 5. Resolved execution bundle

Although V1 may use one physical document, execution should conceptually consume a resolved bundle rather than treating raw source bytes as one indivisible identity.

Conceptually:

```text
source document(s)
       |
       v
parse + validate + normalize
       |
       +--> RitualRevision
       +--> FaultOverlayRevision?
       +--> RunMetadataSnapshot?
       +--> other pinned execution configuration
       |
       v
GraphInstance
```

The exact representation remains open. The important requirement is that future source-layout changes do not require redefining the semantic identities already used by execution and provenance.

The exact authored source should still be retained or referenced for auditability and diagnostics. Source identity and normalized semantic identity are related evidence, not interchangeable concepts.

---

# Execution continuations

## 6. A GraphInstance has a continuation lineage

A GraphInstance represents one pinned execution meaning: exact Ritual revision, relevant execution configuration, fault overlay if present, inputs, and other execution-semantic state.

Physical execution of that GraphInstance may stop and resume. Resume must not depend on retaining one live scheduler process.

GIWRI therefore requires an explicit **ExecutionContinuation** lineage.

Conceptually every GraphInstance begins with a root continuation:

```text
GraphInstance G
    Continuation C0
```

If execution stops and is later resumed from its durable recorded state, the new scheduler/execution session creates a child continuation:

```text
G
└── C0
    └── C1
```

The child continues the same GraphInstance from the exact recorded frontier left by its parent.

The historical observation is not that C1 is a new workflow run. It is that physical execution of the same pinned GraphInstance continued in a new execution continuation.

---

## 7. Continuations are rooted at exact recorded frontiers

An ExecutionContinuation must identify the authoritative frontier from which it proceeds.

The persisted V1 shape is:

```text
ExecutionContinuation
    ContinuationId
    GraphInstanceId
    ParentContinuationId?      # absent for root
    frontier?: [RecordId]       # exact direct segment owned by the parent
```

The root omits both `ParentContinuationId` and `frontier`; a child requires both. `frontier` is a canonical, strictly sorted, duplicate-free list of admitted record identities from the closed set of resumable execution families. It is one immediate-parent segment from a complete point-in-time registry snapshot, not a digest, scheduler queue, wall-clock cutoff, or flattened ancestry copy. The selected lineage follows parent links and composes each immutable segment. This keeps descendant records local while freezing precisely what each child observed.

For the static V1 resume slice, the segment includes Activation origins and the authoritative input, runtime, reuse, Waking, result, resolution, terminal, Capture/Publish boundary, failure, and retained-stdio facts needed to recover admission and lifecycle state, including each Activation's `AdmissionDecision` and the loop and cohort control facts it depends on. A required fact with missing, contradictory, or non-unique ownership fails closed. Mapped Expansion/Gather facts are not yet resumable.

Resume then reconstructs the wake list from those facts.

---

## 8. A simple resume creates a linear continuation chain

The normal user case is linear:

```text
C0 -> C1 -> C2
```

Each continuation proceeds from the exact recorded frontier of its parent. Shared ancestral observations are referenced as the same historical observations rather than duplicated into every continuation.

`giwri resume <execution_continuation:UUID>` selects one exact leaf; it never chooses among siblings by timestamp or identifier ordering. A continuation already known to have a child is not resumed again; the operator selects a leaf child. If the composed branch has no remaining authorized work, resume reports no-work without admitting an empty child. Otherwise it admits one child before any resumed Waking or boundary effect. `giwri why graph-instance` validates the full continuation tree and reports each leaf projection separately, including direct segment membership and Waking/Activation ownership; it never renders siblings as one linear execution.

---

## 9. Concurrent resume creates sibling continuations

A project containing an unfinished GraphInstance may be copied to multiple replicas and independently resumed before those replicas reconverge.

If both resumes start from the same recorded frontier, they create sibling continuations:

```text
G
└── C0
    ├── C1a
    └── C1b
```

Both histories are legitimate observations. Neither may silently overwrite or collapse into the other.

The invariant is:

> **Concurrent resumes from one recorded frontier create distinct sibling ExecutionContinuations.**

When project histories later merge, common ancestral observations converge by stable identity while each continuation's new observations remain causally associated with the continuation that produced them.

GIWRI must surface the divergence rather than treating the combined observations as though one scheduler had produced a single linear continuation.

Branch inspection uses one immutable registry snapshot for the continuation tree and each leaf's recovery projection. Facts admitted under one sibling do not become lifecycle or admission facts in another sibling merely because both are present in the project's merged registry.

This closes the basic identity mechanism previously left open in [`decentralized-project-state.md`](decentralized-project-state.md). Policy for selecting, abandoning, reconciling, or otherwise acting on divergent continuations may remain deferred.

---

## 10. Continuation does not permit execution-semantic drift

An ExecutionContinuation remains inside the same GraphInstance.

It therefore inherits the same pinned execution meaning, including:

- Ritual revision;
- resolved graph/expansion semantics applicable to that instance;
- input identities;
- execution-semantic configuration;
- reuse/retry policy;
- fault-overlay revision and root seed if fault injection is enabled;
- other configuration that participates in the GraphInstance's execution meaning.

Resume must not silently substitute whatever definition or configuration happens to be present in the working files when the command is issued.

The rule is:

> **Same pinned execution meaning, later physical execution -> child ExecutionContinuation.**

> **Changed pinned execution meaning -> new GraphInstance with explicit migration/fork provenance.**

A continuation is therefore not a mechanism for changing fault probabilities, root seed, workflow definition, inputs, or other execution semantics midway through a historical run.

---

## 11. Continuation identity does not perturb fault randomness

Continuation identity is historical provenance. It is not part of the sandboxed execution envelope and must not participate in V1 Waking-level fault-randomization addressing.

Suppose an unresolved Waking would have executed under continuation C0, but the process stops before that Waking begins and the GraphInstance is resumed as C1. Under the same pinned fault configuration, that Waking must receive exactly the same deterministic intervention decision it would have received without the interruption.

Therefore:

> **Resume must not reshuffle synthetic weather.**

`ContinuationId`, parent-continuation identity, scheduler-session identity, and restart count are excluded from the fault locus unless a future feature deliberately exposes some such value to the sandbox as execution-semantic input.

Fault assignment continues to use the semantics frozen in [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md): the effective Waking execution envelope plus retry and revenance coordinates, fault policy/domain, root seed, and derivation algorithm/version.

---

## 12. Continuation and retry/revenance remain different dimensions

Continuation identity must not replace retry or revenance coordinates.

For example:

```text
C0
  Activation A.0
    Waking retry=0 -> retryable failure

process stops

C1
  Activation A.0
    Waking retry=1 -> success
```

The second Waking is simultaneously:

- part of child continuation C1 for historical provenance;
- retry coordinate 1 of the same Activation for execution semantics and fault randomization.

Similarly, a revenant Activation created after resume retains its proper revenance coordinate independent of which continuation physically reaches it.

This prevents restart mechanics from changing the semantic meaning of retries and cyclic control.

---

## 13. Intentional trajectory forking may reuse continuation lineage later

Future research or exploration tooling may intentionally execute multiple futures from one recorded frontier.

Structurally this is the same causal shape as divergent concurrent resume:

```text
C0
├── C1
├── C2
├── C3
└── C4
```

The persistence model should therefore avoid making continuation branching inherently erroneous.

However, V1 does not require a user-facing `fork-continuation` feature, rare-event trajectory splitting, branch-selection policy, or experimental interpretation of sibling continuations.

The V1 requirement is that root continuation, ordinary resume, and sibling divergence can be represented without identity collision or silent collapse. Static-traversal resume and branch inspection are implemented; user-facing trajectory forking and branch reconciliation remain deferred.

---

# Normative invariants

The following invariants should survive concrete syntax and schema choices.

### DB-INV-01 — Physical layout is not semantic identity

Moving a logically identical fault overlay or metadata block between inline and future imported files must not change its normalized semantic identity solely because its source path changed.

### DB-INV-02 — Semantic domains are independently normalized

A change confined to descriptive metadata must not mutate the Ritual revision or fault-overlay revision.

### DB-INV-03 — Executable values cannot hide in metadata

Any value that changes execution must be represented in the pinned execution-semantic configuration even if a descriptive copy also appears in metadata.

### DB-INV-04 — Fault overlay is separate from Ritual lineage

Changing only fault configuration must not imply that the maintained functional Ritual itself became a new conceptual workflow revision.

### DB-INV-05 — Imports are an authoring feature

Future import resolution may change source organization but must resolve to the same normalized execution bundle as equivalent inline authoring.

For Alcove composition this holds at the **flattened-definition identity**, the normalized-definition digest of the flattened Ritual, not at the parent's RitualRevision: the parent's normalized identity deliberately excludes its fills.

### CT-INV-01 — Every GraphInstance has continuation ancestry

Physical execution observations below a GraphInstance must be attributable to a root or descendant ExecutionContinuation.

### CT-INV-02 — Resume starts from recorded facts

A child continuation begins from an exact recorded frontier, never from an unrecorded scheduler-memory snapshot treated as authority.

### CT-INV-03 — Divergent resumes remain divergent

Two resumes from one recorded frontier receive distinct continuation identities and remain distinguishable after replication/merge.

### CT-INV-04 — Continuation cannot redefine the GraphInstance

Changing pinned execution semantics requires a new GraphInstance, not a child continuation.

### CT-INV-05 — Continuation identity is not a fault coordinate

Restart/resume alone must not change deterministic Waking-level intervention assignment.

### CT-INV-06 — Retry and revenance survive continuation boundaries

Retry and revenance coordinates are execution-semantic facts independent of which continuation physically performs the corresponding Waking or reaches the corresponding Activation.

---

# Normative conformance cases

These cases should become executable fixtures as the relevant features are implemented.

## DB-01 — Metadata-only edit

**Setup**

Two execution documents differ only in a descriptive run title or research label.

**Requirement**

- the normalized Ritual identity is unchanged;
- the normalized fault-overlay identity is unchanged;
- the effective Waking envelope is unchanged;
- deterministic fault decisions are unchanged;
- the metadata snapshot/record may differ.

---

## DB-02 — Fault-overlay-only edit

**Setup**

Two execution documents contain the same functional Ritual but different fault probability or root seed.

**Requirement**

- the functional Ritual revision/identity is unchanged;
- the fault-overlay revision/identity changes;
- new GraphInstances pin the appropriate overlay;
- the difference is visible in provenance without pretending the workflow itself was rewritten.

---

## DB-03 — Executable value cannot be metadata-only

**Setup**

A research harness attaches `condition = "retry-2"` but the pinned executable retry budget remains `0`.

**Requirement**

GIWRI executes with retry budget `0`. The descriptive condition label cannot alter retry behavior.

If the intended experiment requires retry budget `2`, that value must be supplied through executable configuration.

---

## DB-04 — Future inline/import equivalence

**Setup**

When imports are eventually supported, compare one self-contained document with a multi-file source set that resolves to the same normalized Ritual, fault overlay, and metadata.

**Requirement**

The normalized semantic object identities are equal despite different physical source layout. Exact source provenance may remain different and inspectable.

**Exercised by** `examples/composed-feature-loop`: composing its parent with its two fills yields exactly the parse of its hand-written inline twin, so both have one flattened-definition identity, and awakening either records the same visits (`crates/giwri-cli/tests/composed_feature_loop_execution.rs`).

---

## CT-01 — Ordinary resume

**Setup**

- GraphInstance G executes in root continuation C0;
- several observations are durably recorded;
- execution stops;
- G is resumed without changing pinned configuration.

**Requirement**

- resume creates child continuation C1;
- C1 references the exact recorded frontier inherited from C0;
- recorded observations from C0 are preserved rather than rerun merely because a new continuation exists;
- unresolved work is reconstructed from authoritative history.

---

## CT-02 — Concurrent copied resume

**Setup**

- an unfinished project containing G/C0 is copied to replicas A and B;
- both replicas resume independently from the same recorded frontier;
- their histories later merge.

**Requirement**

- replica A creates continuation C1a;
- replica B creates continuation C1b;
- C1a and C1b are distinct siblings of C0;
- shared ancestral observations merge idempotently;
- post-resume observations remain attributed to their producing continuation;
- the two futures are not silently collapsed or ordered as though one followed the other.

---

## CT-03 — Resume with changed configuration is rejected as continuation

**Setup**

An unfinished GraphInstance is resumed while attempting to change the Ritual revision, root fault seed, fault-overlay revision, or another pinned execution-semantic value.

**Requirement**

GIWRI must not record this as an ordinary child continuation of the same GraphInstance. The change requires a new GraphInstance with explicit migration/fork ancestry or an error explaining that the existing instance is revision-pinned.

---

## CT-04 — Resume does not perturb fault assignment

**Setup**

Compare two executions with the same pinned fault configuration and semantic Waking locus:

1. uninterrupted execution reaches Waking W;
2. otherwise equivalent execution stops before W, resumes in a child continuation, then reaches W.

**Requirement**

W receives exactly the same deterministic intervention decision and parameters in both cases. `ContinuationId` and restart history do not participate in the fault address.

---

## CT-05 — Retry crosses a continuation boundary

**Setup**

- retry-0 of Activation A fails and is durably recorded in C0;
- execution stops before retry-1;
- child continuation C1 resumes.

**Requirement**

- C1 performs retry-1 of the same Activation A;
- retry-1 remains a mandatory physical Waking and cannot exact-reuse;
- its fault address uses retry coordinate 1, not a reset caused by continuation C1;
- continuation identity is retained as provenance but excluded from the fault locus.

---

## CT-06 — Revenance crosses a continuation boundary

**Setup**

A bounded cycle is partially traversed, execution stops, and a child continuation later returns to a Summon for its next revenant Activation.

**Requirement**

- the revenance coordinate continues from the GraphInstance's semantic history rather than resetting with the new continuation;
- the new Activation undergoes ordinary reuse planning;
- if it exact-reuses, no Waking and no Waking fault draw occur;
- if it executes, fault derivation uses the correct revenance coordinate independent of continuation identity.

---

## Relationship to other architecture documents

This document refines, but does not replace:

- [`technical-spec.md`](technical-spec.md) for the repository-level architecture snapshot;
- [`control-execution-semantics.md`](control-execution-semantics.md) for Activation/Waking/retry/revenance semantics;
- [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md) for Waking fault semantics;
- [`workflow-definition-lineage.md`](workflow-definition-lineage.md) for immutable workflow-definition history;
- [`decentralized-project-state.md`](decentralized-project-state.md) for replication and evidence convergence;
- [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md) for durable record-shape blockers.

Where older text merely states that divergent continuation handling is open, this document supplies the settled causal model: **ExecutionContinuation identity plus an exact parent frontier, with sibling continuations preserved on divergence.** The V1 record shape and leaf-resume behavior are implemented. Divergence-resolution policy remains open.
