# State-transition and dataflow semantic commitments

**Status:** normative architecture freeze for graph dataflow and mutable/immutable state transitions  
**Scope:** activation input resolution, result propagation, reuse, retries/revenance, project-state snapshots, Capture, Preserve, Record, Materialize, Publish, merge/force publication, and mutable project-root safety  
**Non-goals:** freezing Ritual surface syntax, exact CLI syntax, a particular three-way merge implementation, or a particular physical CAS/backend implementation

This document completes the state-transition model that connects GIWRI's immutable storage architecture to graph execution and to the user's ordinary mutable project tree.

The central architecture laws are:

> **Data flows through a Ritual by immutable value reference, never by mutable pathname, producer name, scheduler order, or “latest result.”**

> **Incoming immutable values may overlap only when their materialization projections describe one coherent execution view. Agreement composes; disagreement terminalizes input resolution. Neither case implicitly merges semantic values.**

> **Preserve makes immutable values durable. Record makes historical facts authoritative. Capture composes preservation and recording when importing mutable filesystem state. Materialize projects immutable state into a private Waking view. Publish applies selected immutable state to an external mutable filesystem. Neither Preserve nor Record implies Publish.**

> **The mutable project root is a working projection, not authoritative GIWRI state.**

> **GIWRI-controlled mutation of a mutable filesystem root is preservation-first. State that would be overwritten or deleted becomes recoverable immutable GIWRI state before GIWRI makes it unreachable from the mutable root.**

These laws are independent of whether physical bytes live in SQLite, loose objects, packed/chunked objects, a LAN store, a later remote store, or a local materialization cache.

---

## 1. Terminology

The following terms have distinct meanings and should not be overloaded.

### Preserve

**Preserve** means ensuring selected immutable semantic content is durably available under its logical content identity.

Preservation is about values, not success, approval, or historical observation. Successful outputs, failed candidate evidence, captured project trees, merge results, and other immutable values may all be preserved. Byte-identical values may share one physical representation while remaining referenced by distinct historical observations.

Preserve does **not** by itself assert that a workflow event occurred, select a value for downstream dataflow, or mutate an external filesystem.

### Record

**Record** means establishing an authoritative immutable historical fact or reference in GIWRI history.

Examples include:

- recording a terminal `WakingResult`;
- recording an `ActivationResolution`;
- recording a pre-Waking input-conflict fact and terminal disposition;
- recording a Capture observation/reference;
- recording a definition revision or provenance/effect observation.

A Record that names immutable values may become authoritative only after every referenced value is preserved. Recording does not mean successful workflow execution: failed Wakings and pre-Waking conflicts may record valuable authoritative evidence.

> **Preserve values before recording facts that name them.**


### Capture

**Capture** observes a mutable filesystem state, canonicalizes it as immutable logical content, preserves any novel content, and records a durable Capture observation/reference.

Capture therefore inherently composes preservation and recording.

Capture does not require a Ritual, GraphInstance, Activation, or Waking. A standalone user operation must be possible so manually edited files can enter GIWRI history without running a workflow. Exact CLI syntax remains open; `giwri capture ...` is the conceptual operation.

### Materialize

**Materialize** reconstructs selected immutable logical state as ordinary files/directories for a private execution view. Materialization is execution staging, not a mutation of the user's project root and not an authoritative history event by itself.

### Publish

**Publish** applies selected immutable GIWRI state to an external mutable filesystem destination such as the ordinary project root.

Publish is an explicit effect. It is never implied by preserving output values or recording workflow results.

A workflow may create thousands of immutable branch states, retain and score them, and publish none or exactly one.

Publish observations may carry optional explanatory messages under the accepted semantics in [`operation-message-semantics.md`](operation-message-semantics.md). A message annotates the Publish attempt; it does not alter source identity, destination/mode semantics, effect outcome, dataflow, or reuse. A message declared on a Publish effect in a Ritual derives its source/authorship from the pinned RitualRevision/effect site rather than from the runtime principal that happens to execute the effect.

### Resurrection remains an Interment term

The existing Interment model already uses **resurrection** to mean intentional reopening/continuation of logically interred state in causal history. That meaning remains reserved.

`Publish` is therefore the technical term for immutable-to-mutable filesystem projection. GIWRI must not use “resurrection” as a synonym for Publish in normative architecture or persisted record vocabulary.

---

## 2. Authoritative immutable state and mutable project roots are separate worlds

A long-running Ritual commonly begins from a mutable project root while the user, Git, an IDE, or another process continues changing that root during execution.

GIWRI therefore captures the relevant starting project state once:

```text
mutable project root
        |
      Capture
        |
        v
TreeDigest R0
        |
        v
GraphInstance inputs
```

After Capture, graph execution is causally isolated from later incidental mutations of the external root. All ordinary dataflow proceeds through immutable values derived from `R0` and other declared inputs.

The external project may meanwhile evolve independently:

```text
Graph history:       R0 -> R1 -> R2 -> ... -> R17

Mutable project:     R0 -> human edit -> git checkout -> more edits
```

Neither side silently becomes the other.

This yields a critical invariant:

> **There is no global “current project tree” inside GIWRI execution. There are immutable project states and explicit mutable projections.**

---

## 3. Dataflow is immutable value routing

A graph dependency does not mean “read whatever currently exists at this pathname.” It means “bind this exact immutable semantic value selected through this causal edge.”

The same process-visible path may therefore contain different immutable content in different activations:

```text
Activation A17:
    /app -> TreeDigest 8ac4...

Activation A18:
    /app -> TreeDigest d921...

Activation A19:
    /app -> TreeDigest 8ac4...
```

`read` means immutable authority within one resolved execution view. It does not imply global constancy across the graph.

This distinction is essential for parallel branch execution: many branch states may coexist in CAS while each downstream activation receives only the values selected by its realized causal predecessors.

An input binding contributes a deterministic materialization projection at its declared target. Several bindings may name overlapping scopes without introducing priority or merge semantics. They are compatible exactly when every process-visible node in their overlap is described identically by all projections. Exact same-target/same-value convergence is the trivial case; a broad tree and a narrower file/tree value can also agree when the narrower value is already exactly the corresponding state inside the broad tree. If the projections require different content, different node kinds, or presence versus absence at any common path, they conflict.

---

## 4. Summon, Activation, Waking, and result roles

The existing identity model remains:

- **Summon** — declared executable operation/template;
- **Activation** — one semantic execution obligation/visit;
- **Waking** — one physical execution attempt for an Activation;
- **retry** — another Waking for the same Activation;
- **revenance** — a new Activation created by control recurrence.

Dataflow adds four distinct semantic roles.

### 4.1 Resolved input set

Before reuse planning or physical execution, an Activation attempts to construct an immutable **resolved input set**: the exact values and bindings selected from its causal predecessors and other declared sources, after proving that their materialization projections compose into one coherent execution view.

Conceptually:

```text
ResolvedInputSet for Activation B

workspace:
    source_resolution = Activation A resolution
    source_slot = workspace
    value = TreeDigest R7
    target = /app
    access = read / + edit /src/

config:
    source_resolution = Activation C resolution
    source_slot = config
    value = FileDigest F2
    target = /config.json
    access = read
```

The exact persisted type name remains a schema decision, but this role is frozen: an Activation's successful semantic inputs must be durably reconstructable and must not be rediscovered from mutable ambient state.

### 4.2 Input-resolution conflict

If all required incoming control edges have activated and their immutable source values are available, but those values cannot form one coherent execution view, input resolution fails **semantically** rather than as an engine/staging error.

GIWRI records a durable input-conflict fact and terminalizes the Activation as `input_conflicted`. The conflict fact preserves the exact participating source references/source classes, target paths, access semantics, immutable values, and a deterministic overlap witness sufficient for `--why` and later analysis. A failed input resolution is not represented as though a valid `ResolvedInputSet` had existed.

No Waking exists, no user process runs, and reuse planning is not reached. A later computation that needs the divergent operands binds them explicitly from their original producers at distinct targets and reconciles them as ordinary workflow computation.

### 4.3 Waking result

A `WakingResult` records what one physical attempt produced/observed and what terminal information was retained according to policy.

It may represent success, declared-negative outcome, contract failure, execution failure, or other Waking-backed terminal classes.

Multiple Wakings may exist for one Activation.

### 4.4 Activation resolution

An `ActivationResolution` records which semantic outputs resolve the current Activation for downstream control/dataflow.

Ordinary downstream dependencies consume Activation-resolution values, not arbitrary retained Waking evidence.

For example:

```text
Activation A
    Waking W0 -> retryable failure
    Waking W1 -> success

ActivationResolution A
    workspace -> TreeDigest R7
    report    -> FileDigest Q4
    selected/result basis -> W1
```

Retained evidence from W0 remains historical evidence but does not automatically leak into downstream inputs.

---

## 5. Activation input resolution precedes reuse planning

The execution sequence is conceptually:

```text
realized causal predecessors resolve
        |
        v
assemble declared immutable input projections
        |
        +-- contradictory
        |       |
        |       v
        |   record input-conflict fact + input_conflicted disposition
        |       |
        |       v
        |   no ResolvedInputSet, no reuse, no Waking
        |
        +-- coherent
                |
                v
construct immutable ResolvedInputSet
        |
        v
construct effective Activation envelope
        |
        v
apply substitution/reuse policy
        |
        +-- exact substitution -> ActivationResolution, no Waking
        |
        +-- physical execution required
                    |
                    v
                 Waking(s)
                    |
                    v
             ActivationResolution
```

This ordering is required because exact reuse can only be evaluated against the actual semantic values and execution contract of the current Activation.

[The remainder of this document is unchanged from the prior accepted freeze and continues to govern sections 6–21, including project-state ancestry, Capture/Publish safety, merge/force Publish, effect-attempt ambiguity, conformance cases, and intentionally open syntax/record encodings.]
