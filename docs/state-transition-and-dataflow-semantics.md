# State-transition and dataflow semantic commitments

**Status:** normative architecture freeze for graph dataflow and mutable/immutable state transitions  
**Scope:** activation input resolution, result propagation, reuse, retries/revenance, project-state snapshots, Capture, Preserve, Record, Materialize, Publish, merge/force publication, and mutable project-root safety  
**Non-goals:** freezing standalone CLI syntax, a particular three-way merge implementation, or a particular physical CAS/backend implementation

This document completes the state-transition model that connects GIWRI's immutable storage architecture to graph execution and to the user's ordinary mutable project tree. The accepted Ritual-facing Capture/Publish node semantics are owned by [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

The central architecture laws are:

> **Data flows through a Ritual by immutable value reference, never by mutable pathname, producer name, scheduler order, or “latest result.”**

> **Incoming immutable values may overlap only when their materialization projections describe one coherent execution view. Agreement composes; disagreement terminalizes input resolution. Neither case implicitly merges semantic values.**

> **Preserve makes immutable values durable. Record makes historical facts authoritative. Capture composes preservation and recording when importing mutable filesystem state. Materialize projects immutable state into a private Waking view. Publish applies selected immutable state to an external mutable filesystem. Neither Preserve nor Record implies Publish.**

> **Observation is not authority. Preserving observed bytes makes them durable evidence; only the appropriate authoritative record gives them historical or semantic standing.**

> **GIWRI-controlled views are projections over authoritative immutable history; the view is not the history. Mutable external roots may diverge and become authoritative only through Capture.**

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

Likewise, observing or preserving bytes does not promote them into an `ActivationResolution`, a successful output slot, a resource-limit cause, or any other authority-bearing fact. Those transitions require the record family that owns that meaning.

### Record

**Record** means establishing an authoritative immutable historical fact or reference in GIWRI history.

Examples include:

- recording a terminal `WakingResult`;
- recording an `ActivationResolution`;
- recording a pre-Waking input-conflict fact and terminal disposition;
- recording a Capture observation/reference;
- recording a definition revision or provenance/effect-authority observation.

A Record that names immutable values may become authoritative only after every referenced value is preserved. Recording does not mean successful workflow execution: failed Wakings and pre-Waking conflicts may record valuable authoritative evidence.

> **Preserve values before recording facts that name them.**

### Capture

**Capture** observes a mutable filesystem state, canonicalizes it as immutable logical content, preserves any novel content, and records a durable Capture observation/reference.

Capture therefore inherently composes preservation and recording.

Capture does not inherently require a Ritual, GraphInstance, Activation, or Waking. A standalone user operation must remain possible so manually edited files can enter GIWRI history without running a workflow. Capture is also used at GraphInstance admission, by explicit Capture boundary Summons, and internally by future destructive Publish modes. Those causal roles remain distinct even when they share the same Capture machinery/record family.

### Materialize

**Materialize** reconstructs selected immutable logical state as ordinary files/directories for a private execution view. Materialization is execution staging, not a mutation of the user's project root and not an authoritative history event by itself.

### Publish

**Publish** applies selected immutable GIWRI state to an external mutable filesystem destination such as the ordinary project root.

Publish is an explicit engine-side external transition. It is never implied by preserving output values or recording workflow results, and it is not Waking effect authority.

A workflow may create thousands of immutable branch states, retain and score them, and publish none or exactly one.

Publish observations may carry optional explanatory messages under the accepted semantics in [`operation-message-semantics.md`](operation-message-semantics.md). A message annotates the Publish attempt; it does not alter source identity, destination/mode semantics, outcome, dataflow, or reuse. A message declared on a Publish operation in a Ritual derives its source/authorship from the pinned RitualRevision/Publish site rather than from the runtime principal that happens to authorize or execute the transition.

### Resurrection remains an Interment term

The existing Interment model already uses **resurrection** to mean intentional reopening/continuation of logically interred state in causal history. That meaning remains reserved.

`Publish` is therefore the technical term for immutable-to-mutable filesystem projection. GIWRI must not use “resurrection” as a synonym for Publish in normative architecture or persisted record vocabulary.

---

## 2. Authoritative immutable state and mutable project roots are separate worlds

A long-running Ritual commonly begins from a mutable project root while the user, Git, an IDE, or another process continues changing that root during execution.

GIWRI therefore captures the relevant starting project state **exactly once during GraphInstance admission, before any selected entry Activation becomes eligible**:

```text
mutable project root
        |
      Capture
        |
        v
TreeDigest R0
        |
        v
project.capture pinned on GraphInstance
        |
        v
entry Activations become eligible
```

This admission Capture uses the project `[capture]` authority envelope. It is not lazy first-reference behavior. If the Capture cannot be completed and recorded, graph execution does not begin.

After Capture, ordinary graph execution is causally isolated from later incidental mutations of the external root. All ordinary dataflow proceeds through immutable values derived from `R0`, later **explicitly captured** external observations, and other declared inputs.

The external project may meanwhile evolve independently:

```text
Graph history:       R0 -> R1 -> R2 -> ... -> R17

Mutable project:     R0 -> human edit -> git checkout -> more edits
```

Neither side silently becomes the other. A later explicit Capture Summon can deliberately observe the mutable project again at a specific causal point, but that is a new Capture observation and may only refine the project Capture authority.

This yields a critical invariant:

> **There is no global “current project tree” inside GIWRI execution. There are immutable project states, explicit later Capture observations, and explicit mutable projections.**

---

## 3. Dataflow is by immutable value reference

A graph dependency does not mean “read whatever currently exists at this pathname.” It means “bind this exact immutable semantic value, selected by the consumer's declared input from its own causal history” ([consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) §5.4).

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

**[Amended 2026-09-05]** A `stdin` declaration is dataflow and is *not* an input binding. It selects one immutable file value exactly as an `input` entry does — it is a requirement of the consumer's admission, and it resolves only against a `resolved` producer's `ActivationResolution` — but it states no `target` and no `access`, and it therefore contributes **no projection**. The bytes reach the payload as an ephemeral descriptor and are never a node of the execution view, so nothing about them participates in the overlap and compatibility rules below: a value with no target cannot overlap one that has a target, and two Summons reading the same value on standard input are not a conflict of any kind. The dependency carries the ordering and the explanation; it carries no binding.

An input binding contributes a deterministic materialization projection at its declared target. Several bindings may name overlapping scopes without introducing priority or merge semantics. They are compatible exactly when every process-visible node in their overlap is described identically by all projections. Exact same-target/same-value convergence is the trivial case; a broad tree and a narrower file/tree value can also agree when the narrower value is already exactly the corresponding state inside the broad tree. If the projections require different content, different node kinds, or presence versus absence at any common path, they conflict.

### 3.1 Process I/O crosses the graph only through immutable values

A command Waking uses ordinary process standard I/O internally, but STDIO is not a second graph-dataflow model.

> **STDIO crosses the GIWRI execution boundary only through immutable values. Live streams are never graph values, graph edges, authoritative state, or resumable state.**

The adapters are deliberately one-way across the process boundary:

```text
immutable semantic value
        |
        v
stdin adapter
        |
        v
ephemeral process stdin

ephemeral process stdout / stderr
        |
        v
engine-owned capture
        |
        v
terminal finalization
        |
        v
immutable semantic value or retained evidence
```

The resulting rules are:

- a declared immutable value may be materialized as ephemeral process stdin;
- stdout and stderr may be captured while a Waking runs, but captured bytes are provisional execution evidence while the process is live;
- after a **known successful terminal outcome**, a declared completed capture may be preserved as an immutable semantic value and selected into a declared output slot according to the Summon's contract;
- after a **known execution or contract failure**, a declared capture may be preserved as immutable retained failure evidence;
- if a Waking becomes **ambiguous** before an authoritative terminal result exists, any partial capture that survived may be preserved only as diagnostic evidence. It cannot establish success, populate successful output slots, prove that an external effect did or did not occur, resolve effect ambiguity, or otherwise advance graph state.

Every enabled stdout/stderr capture is finite. Its effective byte ceiling is part of the Waking's `EffectiveResourceCeilings`, even though the enforcement mechanism is engine-owned capture storage rather than a kernel `setrlimit`.

The overflow rule depends on semantic role:

- **semantic capture is exact or failed.** A stdout/stderr capture intended to satisfy a declared semantic output slot must never be silently truncated. If the stream exceeds its effective capture ceiling, the Waking cannot produce that semantic value and terminalizes as `execution_failed` with the registered detail code `stdio_capture_limit_exceeded`. Any bytes already retained are failure evidence only.
- **diagnostic capture may be bounded and explicitly incomplete.** A capture retained only for diagnostics/failure analysis may keep a bounded fragment after its ceiling is reached, but the retained attachment must state that it is truncated/incomplete and record the effective ceiling. Truncation by itself does not replace the Waking's actual terminal disposition.
- **ambiguity stays ambiguity.** A truncated or complete partial capture from a Waking with no `WakingResult` remains diagnostic evidence only. Its existence, size, or apparent final line cannot promote the Waking to a known outcome.

**[Implemented 2026-09-05]** The authored spelling and the retained-fragment strategy are now settled, and both modes above are implemented. The semantic prohibition is unchanged and remains frozen: GIWRI never presents a truncated stream as the complete immutable semantic value emitted by the process.

**Semantic capture** is declared by a stream slot on the Summon's result contract, `slots.<name> = { stream = "stdout" | "stderr", limit = "<bytes>", kind = "file" | "collection" }`, and **stdin** by a Summon-level `stdin = { from = "<producer>.<slot>" }` naming one `file` slot. Both spellings are settled in [`authored-surface-schema.md`](authored-surface-schema.md). Two slots may not claim one stream, because nothing in the model says how one sequence of bytes divides between two named values.

An **empty stream is a value.** For `kind = "file"` it is the empty file value. For `kind = "collection"` — and, deliberately, only for the *stream* adapter — zero bytes is the empty collection `[]`. The path adapter keeps its existing rule: an existing empty file is `contract_failed` with `slot_adapter_failed`. The asymmetry is intended and is stated rather than smoothed over. A file that exists and holds nothing is a producer that wrote something wrong; a command that printed nothing is a command that found nothing, and the two are different facts about the world. The retained fact records `retained_bytes = 0` so that a reader can join the empty capture to the candidate rather than inferring it.

**Diagnostic capture** is the second mode, and it is what happens to a stream *no slot claims*. Such a stream is drained by default into a bounded head-and-tail fragment which becomes retained failure evidence when the Waking fails and is dropped when it resolves. The authored key `diagnostic_capture = "retain" | "discard"` overrides an effective default derived from declared authority: `discard` when the resolved Runtime declares any `secrets`, `retain` otherwise, with a Ritual-wide setting beneath both and an explicit Summon declaration above both. The head and the tail are separately content-addressed so the discontinuity between them is structural rather than a marker inside bytes a reader might mistake for the payload's own.

> **An unclaimed stream is always drained; `diagnostic_capture` decides only what the engine keeps.**

That law is deliberate and is load-bearing. `discard` is a *retention* decision, and it must be provably nothing else: an unclaimed stream is routed through the engine's own bounded reader whichever value is effective, and `discard` simply means the reader drops what it read and records nothing. The payload therefore meets the identical execution contract either way — the same kind of descriptor, the same backpressure, the same behaviour when it writes more than the engine will keep — so a workflow cannot acquire a different execution envelope by declaring a retention preference, and a Runtime that declares a credential does not become distinguishable from one that does not by anything the payload can observe about its own descriptors.

**Both modes share one transport.** Capture is not a convenience layered on top of an inherited descriptor: the engine creates the endpoint, holds the read end, and drains it with a bounded reader, so every ceiling above is *enforced* — the reader stops reading and the Waking is ended — rather than measured after the payload has already written whatever it liked. That is what makes "semantic capture is exact or failed" a property of the mechanism rather than a promise about it. The engine's read end is the enforcement, so it is the engine's alone: both engine-side ends are close-on-exec, and the helper — launched while the engine holds them — carries neither into the payload. A payload that inherited the read end could read its own stream out from under the bounded reader and leave a record that was silently short.

There is no live inter-Waking pipe or channel edge. GIWRI does not define cross-node backpressure, stream fan-out, consumer offsets, partial-stream checkpointing, or restart semantics for connected processes. An implementation may observe or display bytes while a Waking is running, but that observation is not authoritative execution state.

GIWRI also does not resume an arbitrary process in the middle of a Waking. Recovery occurs at durable graph boundaries: a later recovery decision may authorize another Waking or reconcile an ambiguous attempt, and a declared consumer may be admitted on the recorded outcome. A new Waking starts from its Activation's exact immutable resolved inputs rather than from a process-memory image, descriptor set, pipe cursor, or partially consumed stream.

> **GIWRI resumes workflows, not processes.**

See [`control-execution-semantics.md`](control-execution-semantics.md) for how successful, failed, and ambiguous Wakings terminalize or recover, and [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) for why Runtime selection is orthogonal to these adapters.

---

## 4. Summon, Activation, Waking, and result roles

The identity model is:

- **Summon** — declared operation/template; under the accepted boundary model it may be a command, Capture, or Publish kind;
- **Activation** — one semantic execution obligation/visit;
- **Waking** — one physical payload execution attempt for a **command** Activation;
- **retry** — another Waking for the same command Activation;
- **revenance** — a new Activation created by control recurrence.

Capture and Publish boundary Activations resolve through engine-side transition records and create no Waking.

Dataflow adds four distinct semantic roles.

### 4.1 Resolved input set

Before reuse planning or physical command execution, an Activation attempts to construct an immutable **resolved input set** where the operation kind needs one: the exact values and bindings selected from its causal predecessors and other declared sources, after proving that their materialization projections compose into one coherent execution view.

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

The exact persisted type name remains a schema decision, but this role is frozen for command execution: an Activation's successful semantic inputs must be durably reconstructable and must not be rediscovered from mutable ambient state. Publish has a narrower exact immutable source reference; Capture deliberately observes mutable state under its separate authority contract.

### 4.2 Input-resolution conflict

If an Activation has been admitted and its required immutable source values are available, but those values cannot form one coherent execution view, input resolution fails **semantically** rather than as an engine/staging error.

GIWRI records a durable input-conflict fact and terminalizes the Activation as `input_conflicted`. The conflict fact preserves the exact participating source references/source classes, target paths, access semantics, immutable values, and a deterministic overlap witness sufficient for `--why` and later analysis. A failed input resolution is not represented as though a valid `ResolvedInputSet` had existed.

No Waking exists, no user process runs, and reuse planning is not reached. A later computation that needs the divergent operands binds them explicitly from their original producers at distinct targets and reconciles them as ordinary workflow computation.

### 4.3 Waking result

A `WakingResult` records what one physical command attempt produced/observed and what terminal information was retained according to policy.

It may represent success, declared-negative outcome, contract failure, execution failure, or other Waking-backed terminal classes.

Multiple Wakings may exist for one command Activation. Boundary Activations have no WakingResult; their terminal evidence is Capture/Publish-specific.

### 4.4 Activation resolution

An `ActivationResolution` records which semantic outputs resolve the current Activation for downstream control/dataflow.

Ordinary downstream dependencies consume Activation-resolution values, not arbitrary retained Waking evidence. An explicit Capture Activation may resolve one immutable file/tree slot through its CaptureRecord. A Publish Activation exposes no value slots, so its resolution/terminal disposition participates only in control.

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

For command Activations, the execution sequence is conceptually:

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

This ordering is required because exact reuse can only be evaluated against the actual semantic values and execution contract of the current command Activation.

A cache lookup must never decide which inputs an Activation receives. Likewise, materialization conflict is not discovered by allowing an arbitrary filesystem overlay order to win: coherence is a semantic property of the declared immutable projections and is decided before the Waking execution view is staged.

An input conflict is deterministic for a pinned definition and exact incoming values. It is therefore a legitimate terminal control outcome, not an infrastructure crash. A recovery Summon may name it in its own `when` (`{ producer = "<p>", disposition = "input_conflicted" }`). Because the conflicted Activation has neither an `ActivationResolution` nor a triggering Waking, recovery must obtain operands directly from their original producers rather than pretending the conflicted node produced a value or evidence.

Boundary Summons do not enter command reuse planning. An explicit Capture performs a fresh mutable observation per Activation; a Publish performs its engine-side transition per Activation.

---

## 6. Retry and revenance dataflow

A retry is another physical attempt at the **same command Activation**. Therefore:

> **Every retry uses exactly the same resolved semantic input set as the Activation it retries.**

If unrelated branches produce newer/different values while a retry is pending, those values do not flow into the retry.

If an execution should consume different upstream values, it requires a new Activation.

An `input_conflicted` Activation has no Waking and therefore nothing to retry. Recovery is either a declared consumer admitted on the `input_conflicted` fact or a new Activation to be created through ordinary recurrence/revenance with a newly resolved causal input set.

A revenance is such a new Activation. A command Activation resolves its inputs again at the new semantic visit and then undergoes ordinary reuse planning when its inputs are coherent. An explicit Capture revenance performs another fresh Capture at its new causal visit. A Publish revenance is a new external transition, not a retry of an earlier Publish attempt; `publish_ambiguous` may never automatically create one.

Conceptually:

```text
B activation 1
    workspace = R7
    Waking 0 fails
    Waking 1 retries with R7

... control recurs ...

B activation 2
    workspace = R12
    ordinary reuse planning applies
```

This extends the existing law:

> **Retries execute again. Revenances revisit.**

---

## 7. Exact substitution and content deduplication are different

Two executions that produce byte-identical output may share one `ContentDigest` and physical storage while remaining distinct execution observations.

Likewise, exact substitution is not “the CAS already has these bytes.” It is a semantic decision that a prior compatible recorded result may resolve the current command Activation without physical execution.

A compatibility decision is based on the effective Activation semantics, including where relevant:

- Summon/executable definition revision;
- exact resolved semantic input values;
- filesystem target paths and visibility/mutability scopes;
- structured/mapped bindings;
- prior-evidence bindings exposed to the execution;
- runtime/tool/model semantics;
- Runtime capabilities, typed Waking-effect authority, and resource/runtime constraints that can change behavior;
- output/result contract;
- reuse policy.

Historical observation identity such as `GraphInstanceId`, `ActivationId`, `WakingId`, scheduler order, CAS backend, or materialization strategy does not prevent exact compatibility unless deliberately exposed as execution semantics.

When exact substitution occurs, the current Activation still receives its own current-run `ActivationResolution`:

```text
Historical Activation H
    output workspace -> R8

Current Activation A
    exact substitution from H
    no Waking

ActivationResolution A
    workspace -> R8
    substitution provenance -> H
```

Downstream causality remains through current Activation A. Historical substitution provenance remains separately inspectable.

Boundary Capture/Publish operations are not exact-substitution candidates: their purpose is to make or apply a current external observation/transition. Content-addressing may still deduplicate equal captured bytes without collapsing observation identity.

---

## 8. Prior evidence is explicit dataflow, not ambient cache context

A retained failure, rejected candidate, transcript, evaluator result, or other historical artifact is not automatically visible to future Wakings merely because it remains in CAS.

If prior evidence is intentionally exposed to a fresh execution, it becomes an explicit semantic binding in the resolved input/evidence set.

Thus these remain separate decisions:

1. may a prior result substitute for execution?
2. what prior evidence, if any, is visible to a fresh execution?

A new Waking that sees prior evidence must include that visibility in its effective execution envelope and exact-reuse/fault semantics where relevant.

An `input_conflicted` Activation has no Waking evidence of its own. Its conflict record is engine provenance/control state, not ambient semantic input. A future surface may explicitly project conflict metadata as a value, but V1 recovery normally binds the conflicting semantic operands themselves from their original producers.

---

## 9. Edited project state publishes as a canonical immutable tree value

Execution views may be composed from broad reads and narrow edits/outputs, but retained project/workspace state should collapse back to canonical immutable Merkle state when recorded.

For example:

```text
input workspace = R0
read /app/
edit /app/src/
```

may produce:

```text
R1 = canonical whole /app tree after retained edits
```

The implementation need only create novel Merkle nodes along changed paths; unchanged files/subtrees retain their existing content identities.

This makes downstream state flow simple:

```text
Activation C.workspace -> TreeDigest R1 -> /app
```

rather than requiring every consumer to reconstruct an accumulating patch stack.

Smaller separately named outputs remain ordinary independent output values where the Ritual declares them that way.

---

## 10. Divergent immutable states never merge implicitly

Parallel branches commonly produce:

```text
        R0
       /  \
     R1    R2
```

There is no naturally correct “latest” or “combined” state.

A downstream Activation may consume them as separate values, or an explicit merge/reconciliation computation must produce a new immutable state:

```text
R1 \
    Merge -> R3
R2 /
```

GIWRI must never combine branch state based on completion order, last writer wins, mutable pathname coincidence, or object-store insertion order.

> **Combining divergent state is computation. It is never implicit storage behavior.**

This does not forbid **coherent overlap**. If two incoming immutable values project identical content onto the same process-visible node(s), accepting both introduces no new state; each is simply evidence for the same execution-view fact. If they differ anywhere in their overlap, the consumer becomes `input_conflicted` instead of receiving a synthesized merge.

Thus a whole tree at `/workspace` and a file at `/workspace/config.json` may compose only if that tree already contains exactly that file at that relative path. If the tree contains another file or contains no such path, the facts disagree. Likewise, two distinct trees at the same target never gain a union merely because their internal changes happen to be disjoint.

---

## 11. Capture semantics

Capture is the ordinary ingress operation from a mutable filesystem into immutable GIWRI state.

Conceptually:

```text
mutable filesystem tree
        |
canonical filesystem walk
        |
Merkle/content identity
        |
store novel immutable objects
        |
record CaptureRecord/reference
```

A Capture observation is distinct from content identity. Two captures at different times may point to the same `TreeDigest` without duplicating bytes or falsely becoming one historical observation.

Capture has several distinct causal roles:

- **GraphInstance admission Capture** — exactly once per GraphInstance under the project `[capture]` grant, before any selected entry Activation becomes eligible; its result is pinned as `project.capture`;
- **explicit Capture Summon** — a fresh observation at its authored causal point, which may be an entry or later node and may only refine the project `[capture]` grant;
- **standalone manual Capture** — an operator/direct observation outside Ritual execution;
- **internal preservation Capture for future destructive Publish** — a real durable observation associated with the PublishAttempt, not an authored Capture predecessor;
- later external-state reconciliation operations.

`project.capture` is therefore not a hidden Capture Summon and is not performed on first reference. Explicit Capture Summons are not entry-only. Capture include/exclude syntax remains the existing path-scope algebra rather than becoming a glob language.

Exact standalone CLI syntax and capture-label metadata are not frozen. Ritual-facing Capture semantics are frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

---

## 12. Publish semantics

Publish is the ordinary egress operation from immutable GIWRI state to an external mutable filesystem.

A Publish operation has at least conceptually:

```text
source immutable value/tree
external destination
publication mode/policy
PublishAttempt identity
outcome/progress evidence
[destination pre-state evidence when the mode can displace state]
```

Any retained immutable state may be selected for after-the-fact standalone Publish, including:

- a successful final Activation result;
- an intermediate branch state;
- a mapped member's state;
- retained failure/negative evidence;
- a manually captured state;
- a merge result;
- an explicitly selected historical `ContentDigest`/tree.

This capability is intentionally broader than “publish final workflow success.” It supports debugging, experimental inspection, recovery, and branch selection.

Publish exists both as a standalone user operation and as a dedicated built-in graph state-transition operation. The accepted Ritual-facing boundary-Summon shape is frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md); exact standalone CLI spelling remains open.

Publish mutates shared external filesystem reality, but it is **not Waking effect authority**. Its provenance is a `PublishAttempt` caused either by direct invocation or, for graph-authored Publish, by the boundary Activation.

A Publish boundary Summon has no value slots: it is a dataflow sink. Consumers may still be admitted on its recorded disposition (`after`, `when`).

---

## 13. Publication modes

The architecture defines safe/create-only, merge, and force as semantic publication modes. All three are implemented. The `0.3.0` **boundary-Summon authored surface exposes only safe/create-only Publish and therefore has no `mode` key**: merge and force are standalone operations (`giwri publish <ref> --to <path> --mode {merge|force} [--base <ref>]`) and may join the Ritual surface additively rather than being accepted as knowingly unexecutable authoring.

### 13.1 Safe/create-only Publish

Default/safe Publish may create destination paths that do not exist but must not overwrite or delete existing destination content.

If a required path collision is established before mutation, the operation fails as `execution_failed` without mutating the colliding state.

Because safe Publish displaces no pre-existing state, it does **not** perform a destination preservation Capture merely for ceremony.

This is appropriate for new experiment reports, summaries, generated artifacts, and other outputs intended to coexist with existing project content.

Safe Publish consumes one immutable **file or tree**. Standalone invocation selects the source by `ContentRef` — a bare 64-hex content id or a full canonical digest ([`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §2.5) — and dispatches on the resolved logical kind: a tree publishes as above; a bare file-content value publishes as exactly one created destination file, byte-exact, at mode `0644` (a file value carries no intent flags, so an executable single file is published from the tree that records its bit); any other kind is refused before external mutation, naming the kind.

Every Publish mode renders tree entries into host state through the operating-system codec of [`portable-tree-and-effect-semantics.md`](portable-tree-and-effect-semantics.md): a tree carries intent flags only, an entry the destination filesystem cannot represent is a refusal naming it, and a mode that writes over existing destination state adjusts only the access bits the tree's flags govern, preserving a narrower host-declared mode unchanged.

### 13.2 Merge Publish

Merge Publish reconciles a selected immutable target with current mutable destination changes rather than discarding either side.

The required ordering is preservation-first **inside the Publish transition**:

```text
source target = R17
expected/common base = R0
current mutable destination = W
        |
internal Capture W
        |
preserve RW / record Capture
        |
three-way merge(R0, R17, RW)
        |
        +-- conflict -> preserve all immutable states; do not mutate destination
        |
        +-- success -> R18
                         |
                       preserve R18 / record merge result
                         |
                       mutate destination toward R18
```

The exact file-level merge implementation is not frozen. It may delegate to mature tooling where appropriate. What is frozen is that merge computation happens against preserved immutable operands, the merged result becomes immutable GIWRI state **before** external mutation, and the graph author is not responsible for wiring a Capture predecessor to make this safe.

The V1 algorithm is **whole-file three-way resolution**, and the base `R0` is **explicit and required** — never inferred, because a merge run against a guessed common ancestor is a merge nobody authorized. Per path, over the three operands and nothing else:

| target vs destination | target vs base | destination vs base | result |
| --- | --- | --- | --- |
| equal | — | — | nothing to do |
| differ | equal | — | the destination's own change stands |
| differ | differ | equal | the target's change lands |
| differ | differ | differ | **conflict** |

A kind disagreement (a file where a directory is needed, a symlink where a file is) falls out of the same comparison. A resolution that would place a leaf where another resolved path needs a parent directory is not a state a filesystem can hold, and conflicts at the path underneath.

Intra-file merging is **open**: V1 does not reconcile inside a file, so a file both sides changed to different content is a conflict rather than a hunk-wise reconciliation. A conflict mutates nothing — the destination is exactly as it was found, and all three operands are preserved.

The merged result `R18` is preserved before the first destination byte moves, so it exists whatever becomes of the mutation that follows (§16).

### 13.3 Force Publish

Force Publish explicitly bypasses reconciliation and applies the selected immutable state over conflicting managed destination state.

However:

> **Force bypasses reconciliation. It does not bypass preservation.**

Before GIWRI overwrites or deletes existing managed destination state, the current destination state that would otherwise be lost must become recoverable immutable GIWRI state through an **internal preservation Capture owned by the Publish transition**.

Conceptually:

```text
source target = R17
current mutable destination = W
        |
internal Capture/preserve RW / record Capture
        |
(no merge)
        |
apply R17 to managed destination state
```

A user may later Publish `RW` again if the forced choice was wrong. The `PublishAttempt` names `RW` in its `preserved_pre_state` member, so the state that undoes a forced choice is recorded rather than reconstructed.

Force's deletion authority is `--base` and nothing else (§14). Without one, force replaces conflicting managed paths and deletes **nothing**: there is no recorded statement that any path was managed and is now gone, so inferring a deletion would be inventing one. With one, the managed transition set is the base's paths together with the target's.

Merge/force Publish remains engine-side and therefore does not itself reopen Waking filesystem authority or Waking supplementary-group/credential provenance.

---

## 14. Managed state and destination-only disjoint files

Publishing a project-state transition should not imply that every destination-only file beneath the directory root is automatically deleted.

For a target state `R17` derived from a known base `R0`, the managed transition set is conceptually the paths represented by the relevant base/target project-state scope. `--force` may replace or delete conflicting managed paths so that the managed projection matches `R17`.

Entirely disjoint destination-only files that are outside that managed transition may remain in the mutable tree.

Consequently, after successful Publish:

- the managed projection corresponds to a recorded immutable state;
- unrelated extra mutable files may coexist;
- if they remain, the next explicit/admission Capture incorporates them only if they fall inside its effective Capture authority and selection.

A future explicit clean/prune operation may deliberately remove destination-only material, but Publish must not acquire that stronger destructive authority implicitly.

---

## 15. Preservation-first mutable mutation

If GIWRI claims to structurally prevent data loss, a naive “hash destination, then copy over it” sequence is insufficient because another process could change a file after it was hashed but before replacement.

The implementation contract is therefore stronger:

> **GIWRI must not irreversibly unlink or overwrite mutable state under its control until the exact displaced state is recoverable through recorded immutable GIWRI content or equivalent preservation staging that will be recorded before becoming disposable.**

A platform-specific implementation may use private staging, descriptor-relative no-escape operations, atomic rename/exchange, filesystem snapshots, or another mechanism. Exact mechanics are not semantic, but a check-then-use path containment race is not sufficient enforcement for a boundary operation executed with the invoker's credentials.

For a Publish mode that can overwrite or delete existing state, the semantic properties are:

1. source immutable state is known;
2. destination pre-state is captured/preserved **inside the Publish transition**;
3. any novel displaced bytes become recoverable immutable content before GIWRI destroys the live reference to them;
4. replacement is prepared/applied;
5. resulting managed projection is verified where practical — the implementation re-observes every managed path through the descriptors the apply held and compares kind, executable bit, and content against what was intended, so a node something else changed between the rename and the verification is caught rather than reported as published;
6. Publish outcome/progress is recorded as provenance.

Safe/create-only Publish is intentionally outside steps 2–3 because it never overwrites or deletes existing state: collision is refusal before the colliding state is mutated, so there is no displaced pre-state to preserve.

A crash may leave a mutable root requiring repair after mutation has begun, but GIWRI-controlled destructive publication must not make the displaced pre-state unrecoverable.

---

## 16. Publish does not change source identity

Publishing an immutable value — file or tree — does not mutate or consume it.

The same value may be published repeatedly to different destinations or at different times:

```text
TreeDigest R17
    |
    +-- PublishAttempt P1 -> destination A -> resolved
    +-- PublishAttempt P2 -> destination B -> execution_failed
    +-- PublishAttempt P3 -> destination C -> publish_ambiguous
```

These are separate transition observations referencing one immutable source.

A merge-mode Publish may additionally create a new immutable merge result `R18`. `R18` exists independently of whether the subsequent external filesystem mutation resolves successfully.

---

## 17. Built-in Publish node

Publish is a dedicated GIWRI infrastructure state-transition operation rather than requiring a workflow author to shell out to `cp`, `rsync`, or arbitrary project-root mutation.

This does not violate GIWRI's semantic opacity about workflow domain purpose. Publish expresses generic engine-level mutable/immutable boundary semantics, analogous to a Manual Gate expressing generic control semantics.

A common workflow becomes:

```text
GraphInstance admission Capture -> R0
      |
parallel implementations -> R1, R2, R3, ...
      |
score/select
      |
selected workspace R17
      |
Publish [safe initially; merge/force future]
      |
mutable project root
```

A workflow is equally valid with no Publish node at all.

A Publish Summon has no output slots and is therefore a **dataflow sink**, but consumers may still be admitted on its recorded disposition. A notification or human-review Summon whose `when` names `publish_ambiguous` is therefore valid; consuming “the published files” as an implicit value is not.

> **A GraphInstance does not inherently modify the user's working tree. Only an explicit engine-side external transition such as Publish does.**

---

## 18. Publish ambiguity is a first-class transition outcome

Publish exposes the distinction between immutable source/result state and confirmation of external mutable destination state.

For any mode that has begun external mutation:

```text
immutable source/result preserved
        |
PublishAttempt begins
        |
external filesystem mutation
        |
resolved / execution_failed / publish_ambiguous
```

If external mutation fails after an immutable merge result or source was preserved, that immutable state remains valid regardless of destination outcome.

`execution_failed` means the Publish attempt can establish failure without uncertain external mutation — for example a safe-mode collision established before the colliding state is changed.

`publish_ambiguous` means mutation may have occurred but GIWRI cannot establish that the destination reached the complete intended state. A safe Publish that created several paths and then loses power can therefore be `publish_ambiguous` even though safe mode never overwrites an existing path.

The `PublishAttempt` retains whatever progress facts GIWRI established before ambiguity. There is no automatic replay and no automatic cleanup. Diagnosis, a later explicit Capture, notification, or human review may be admitted on it, but `publish_ambiguous` must not automatically admit a second Publish as a retry shortcut: validation refuses a Publish any of whose alternatives an upstream `publish_ambiguous` can satisfy (plan §7.3).

This is separate from Waking `ambiguous_retry`: no Waking exists and the uncertainty concerns destination state relative to Publish intent rather than whether arbitrary payload code may have exercised Waking external-effect authority.

---

## 19. Relationship to storage/materialization

The full state path is now:

```text
external mutable project tree
        |
GraphInstance admission Capture or later explicit Capture
        |
        v
immutable logical Merkle/CAS state
        |
        +-- graph dataflow by immutable value reference
        |        |
        |        +-- coherent input projections -> ResolvedInputSet
        |        +-- contradictory projections -> input_conflicted
        |
        +-- Materialize -> private Waking execution view
        |                     |
        |                   execute
        |                     |
        |                 terminal harvest
        |                     |
        |                   Record
        |                     |
        +<--------------------+
        |
      Publish
        |
        +-- future destructive modes internally Capture displaced state first
        |
        v
external mutable project tree
```

Physical storage synchronization, local materialization caches, reflinks, copies, mount namespaces, packing/chunking, and remote object stores sit underneath these semantic transitions and must not change them.

---

## 20. Required conformance cases

Before the first durable state-transition schema is frozen, executable fixtures should demonstrate at least:

1. two parallel branches derived from one project tree produce distinct immutable descendants without clobbering;
2. two downstream read-only activations may correctly materialize different tree digests at the same `/app` path;
3. exact same-target bindings of the same immutable value converge into one coherent execution view;
4. a broad tree input and a narrower input inside it compose when the narrow projection exactly matches the broad tree at that path;
5. the same broad/narrow pair terminalizes the Activation as `input_conflicted` before Waking when the narrow value differs or the broad tree lacks the asserted path;
6. two different tree values at the same target never recursively union; they produce `input_conflicted`;
7. a recovery Summon admitted on `input_conflicted` explicitly consumes the divergent operands from their original producers;
8. a retry receives exactly the same resolved inputs as the original Waking even if other branches record newer states;
9. an input-conflicted Activation creates no Waking and is never treated as retryable physical execution;
10. a revenant command Activation may resolve a different input tree and then independently exact-reuse, execute, or input-conflict;
11. exact substitution produces a current ActivationResolution with explicit historical substitution provenance;
12. retained failed-attempt evidence does not become ordinary downstream dataflow without an explicit binding;
13. divergent branch states are never implicitly merged by scheduler/storage order;
14. standalone Capture preserves a manually edited project tree and records the Capture observation without a GraphInstance;
15. Capture of byte-identical state can reuse content identities while retaining distinct Capture provenance;
16. GraphInstance admission performs exactly one project Capture before selected entry Activations become eligible and every `project.capture` consumer receives that same pinned value independent of scheduler/first-reference order;
17. failure to complete/record the admission Capture prevents graph execution rather than producing a hidden failed Activation;
18. an explicit Capture Summon may be an entry or later node, performs a fresh observation per Activation, and can only refine the project `[capture]` authority;
19. Capture Summon include/exclude syntax remains path-scope based and cannot widen project exclusions or use alias/symlink escape to gain authority;
20. safe Publish refuses an established overwrite collision as `execution_failed` without mutating that colliding destination state and without requiring a destination pre-Capture;
21. safe Publish interrupted after creating some paths records `publish_ambiguous` when complete intended destination state cannot be established, while retaining established progress and immutable source identity;
22. `publish_ambiguous` may admit diagnosis/notification/review Summons but never an automatic second Publish;
23. Publish has no value outputs; downstream computation that needs the same immutable value binds its original producer;
24. merge Publish internally captures the current destination, preserves the successful merged state, records the merge result, and only then mutates the destination;
25. merge conflict preserves base, source, and captured destination state and leaves the mutable destination unchanged;
26. force Publish internally preserves the displaced destination state before overwriting managed paths;
27. force Publish can be reversed by publishing the preserved pre-force tree;
28. destination-only disjoint files survive ordinary force publication when outside the managed transition set;
29. a crash at every preservation/application boundary cannot make GIWRI-displaced bytes unrecoverable;
30. Publish failure/ambiguity does not invalidate or mutate the immutable source/merge result;
31. project-root and reserved-path containment for Capture/Publish is race-resistant against mutable symlink/path aliases, including refusal of `.giwri`, `.git`, and engine-private state;
32. merge/force Publish does not create Waking filesystem authority or Waking credential provenance;
33. physical storage/materialization backend changes do not alter resolved input/dataflow identity or input-coherence decisions.

---

## 21. What remains intentionally open

This freeze does not determine:

- exact standalone CLI syntax for selecting a historical tree/Activation/Waking/output slot or invoking Capture/Publish directly;
- exact persisted physical record names/encodings for `ResolvedInputSet`, input-conflict facts, Capture, or Publish attempts beyond the semantic obligations already frozen;
- exact three-way merge algorithm or whether a particular project delegates source merge to Git;
- exact user-facing conflict-resolution UI;
- exact platform mechanism used for preservation-first replacement; the Capture/Publish descriptor walk and project-root containment are settled;
- content-defined chunking, delta packing, remote storage, or physical representation;
- future clean/prune semantics for destination-only files;
- the future authored spelling of merge/force mode once those modes are implemented.

Whether Capture/Publish boundary Summons may be expansion templates is no longer open either: [`boundary-summon-expansion-template-decision.md`](boundary-summon-expansion-template-decision.md) prohibits it for `0.3.0`, graph validation enforces the prohibition, and the frozen GatherPopulation disposition encoding is therefore unchanged.

The Ritual-facing Capture/Publish semantics themselves — admission Capture, explicit Capture refinement, safe-only initial Publish, no Publish value slots, consumer admission on boundary outcomes, `publish_ambiguous`, and internal preservation Capture for destructive modes — are no longer open; they are frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md).
