# GIWRI Architecture Snapshot

> **Nothing is dead. It is merely cached incorrectly.**
>
> — Skivrik Gravegrin, Senior Dependency Necromancer

This repository document is the current architecture snapshot for GIWRI. It summarizes implementation-facing boundaries and points to the narrower normative semantic documents where details are frozen. Historical external Draft 0.9 material is no longer authoritative when it differs from the repository.

## Product definition

GIWRI is a **Rust-first, local-first declarative execution engine for empirical agentic graph engineering**.

Its shortest definition is:

> **Build-system-style incrementality underneath an agent workflow control graph.**

The generic substrate is intentionally mundane: shell commands connected by a declared engineering graph. Agents, compilers, tests, Blender renders, simulations, HTTP clients, evaluators, optimizers, and ordinary scripts are graph participants rather than privileged orchestration categories.

GIWRI is deliberately **semantically opaque to node purpose**. Terms such as candidate, evaluator, scorer, worker, reviewer, or winner belong to workflow authors and higher-level systems, not the GIWRI execution ontology.

GIWRI is equally opaque to semantic identity **inside** arbitrary artifacts. It does not define a generic “same meaningful sub-artifact” relation for source spans, symbols, mesh regions, image regions, model components, or binary structure. Domain analyzers such as a future Woundkeeping source-correspondence tool may derive those relations and emit ordinary immutable artifacts; GIWRI preserves, routes, and records provenance for those outputs without turning their ontology into an execution primitive. Preserve itself does not invoke such analyzers or perform hidden domain-specific post-processing: if a Ritual wants derived interpretation, that interpretation is explicit workflow computation over immutable values.

GIWRI governs declared inputs, outputs, private filesystem bindings, resources, external-effect authority, reuse, scheduling, gates, attention, and provenance.

Its runtime boundary is:

> **The pinned definition declares executable templates, expansion sites, and permitted connectivity. Runtime may traverse declared control and instantiate finite mapped activations at declared expansion sites from preserved finite collections. Runtime may not introduce undeclared executable definitions or connectivity relations.**

Mapped runtime multiplicity is therefore part of the architecture. Dynamic dependency discovery and arbitrary runtime topology construction are separate mechanisms and remain outside the current design center.

## Crates

A crate's name is its responsibility, and the responsibility is one sentence. Three crates sit beneath the engine and carry written charters:

| crate | charter | may depend on |
|---|---|---|
| `giwri-domain` | The recorded nouns of GIWRI history, the invariants that hold them true, and the canonical bytes they are identified by. | nothing in the workspace |
| `giwri-grammar` | The two authored files as text: parsed one key at a time, rejected where the surface does not define them; the relations between their tables that hold before any Ritual is validated (a Capture selection refining a grant); and the reserved vocabulary those files may and may not name. | `giwri-domain` |
| `giwri-ritual` | What a parsed Ritual means: its validated dependency graph, loop forest, and execution plan, its static topology, its Capture boundary, and the identity of the documents that define it. | `giwri-grammar`, `giwri-domain` |

`giwri-threshold` carries a fourth charter of its own — the operating-system boundary, beside `giwri-domain` rather than beneath it — and names no GIWRI crate at all. All four rows are enforced by `scripts/crate-dependency-check.py`, which reads every dependency table of each manifest and resolves what a renamed or workspace-inherited key actually names. The rule is a manifest check rather than a compile-time one because all four crates are pure: `scripts/portable-check.sh` refuses a pure crate that depends on an impure one by cross-compiling it, but `giwri-domain` depending on `giwri-grammar` would cross-compile cleanly.

### Where a new type belongs

The test is **"would this exist if no file were ever authored?"**, not "does it appear in a record".

- `giwri-domain` holds what is true of records regardless of what any authored file says: identity primitives, record structure, the bytes a record is identified by, and the facts about a project root that the engine states on its own authority.
- `giwri-grammar` holds what the authored files can say — their keys, their closed vocabularies, their schema versions, and the relations over the authored tables — **even when a record stores a value of one of those types**. A record that stores a `Disposition`, a `BindingKind`, or the `SchemaVersion` its digests were taken under stores a value whose *type* is grammar's; the record's own layout belongs to the encoder that writes that family, and the number versioning every layout belongs to domain.
- `giwri-ritual` holds what is derived from a parsed Ritual.

A string that two crates both state as a fact is defined in the lowest crate that states it and re-exported upward.

Four cases are worked, because each of them was placed wrongly at least once:

| item | home | why |
|---|---|---|
| `SchemaVersion`, `DomainSchemas` | `giwri-grammar` | the authored surface's own version history; history reads it back as provenance, which does not make it history's |
| `ViewPath` | `giwri-grammar` | the authored spelling of a path inside a Waking's view, constructed from parsed TOML |
| `ENGINE_RESERVED_CAPTURE_SEGMENTS` | `giwri-domain` | a fact about every project root whether or not a `giwri.toml` exists; grammar re-exports it as vocabulary the files must respect |
| `CANONICAL_RECORD_SCHEMA` | `giwri-domain` | it versions every record body every crate writes, not any one family's members, so it lives beside the encoder |

Record member names are a separate home again: they are spelled by the encoder that writes the family — `giwri_ritual::record_members` for the Ritual-document records — and versioned independently of the authored surface, so an authored-key rename can never silently alter recorded bytes.

## Boring execution kernel, rich immutable evidence

> **Boring execution kernel, rich immutable evidence.**

This is a top-level architecture law.

The execution kernel should remain deliberately narrow. It is responsible for planning and traversing the declared graph, materializing execution state, assigning work to compatible workers, enforcing execution/control semantics, recording terminal outcomes, and recording authoritative facts about what occurred.

It should **not** contain the analytical meaning later derived from those facts.

The kernel records facts. Higher layers interpret them.

That means the kernel may record detailed immutable typed evidence such as:

- exact workflow-definition revision and normalized-definition identity;
- normalized effective non-secret configuration and execution/treatment configuration;
- graph-instance, Summon, activation, Waking, retry, and revenance identities;
- ready, queue, start, finish, record, and resolution timestamps;
- retry, reuse, admission, and terminal-state decisions;
- execution failure, contract failure, and declared-result classes;
- recorded artifact and retained-failure-evidence references;
- declared runtime/resource contracts and observed resource use where practical;
- fault/intervention provenance and other execution overlays;
- enough engine/runtime identity to explain observations without pretending the declared state exhausts reality.

The kernel should not own derived concepts such as path entropy, p90 latency, retry marginal value, edge importance, graph quality, workflow recommendations, counterfactual predictions, simulator models, or longitudinal research conclusions. Those belong to downstream analytics and research tooling and should be recomputable from retained evidence.

> **Preserve observations; recompute interpretations.**

> **Observation is not authority. Preserved evidence acquires historical or semantic standing only through the authoritative record that owns that meaning.**

> **Views are projections over authoritative immutable history; the view is not the history.** Materialized trees, mutable project projections, operator views, indexes, caches, and physical whole/chunked representations may change or be rebuilt without becoming the logical state or authoritative facts they project.

Facts should flow outward from authoritative execution and definition history into analytics, simulation, visualization, and policy research. Analytical authority must not silently flow backward into historical execution.

## Every Waking is bounded work

> **Every Waking is bounded work.**

Before a command Waking may launch, GIWRI resolves `EffectiveResourceCeilings`: the generic machine-resource-ceiling sub-component of the already-established effective Waking execution envelope. Every active dimension is finite. Omitted authoring resolves from pinned execution resource policy rather than becoming unlimited or adopting an executor's ambient defaults.

The existing finite wall-clock ceiling is the first implemented member of this sub-component. Additional generic dimensions are mechanism-gated: the current Linux sandbox has `setrlimit` seams for CPU, address space, file size, descriptors, processes, and core files, but their public semantic names are not frozen until real mechanism tests establish what each can honestly guarantee at Waking scope. In particular, per-file `RLIMIT_FSIZE` is not a whole-Waking storage bound. Engine-owned stdout/stderr capture, which had the same obligation, discharged it on 2026-09-05: every capture has a finite effective ceiling enforced by a bounded engine-side reader, and each ceiling is recorded on the Waking's envelope.

An executor that cannot enforce required `EffectiveResourceCeilings` refuses before payload launch; it does not silently weaken or clamp the Waking's contract. Retry preserves the same ceilings. Hard simultaneous-execution limits are not part of the Waking envelope: they belong to the execution machine/host and will be designed later together with Servitor scheduling policy, including remotely managed execution, after the single-Waking ceiling model is fully defined and implemented.

GIWRI does not infer API request counts, model tokens, agent turns, provider credits, dollar costs, SaaS quotas, or similar application-specific economics from arbitrary commands. A future typed harness/interface may own such semantics; the generic execution kernel does not.

See [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) for the normative model and [`execution-sandbox-isolation.md`](execution-sandbox-isolation.md) for backend enforcement mechanics.

A later system may use historical evidence to propose a new Ritual revision, retry policy, evaluator placement, recovery path, or other graph change. That proposal becomes a new explicit definition revision and, when executed, a new experiment. The scheduler does not silently mutate the graph because an analytical layer decided a prior choice looked inefficient.

This separation is the primary defense against integration coupling as GIWRI grows into richer graph measurement, longitudinal analysis, fault campaigns, workflow-definition lineage, and simulation tooling.

Detailed evidence does not mean indiscriminate environment capture. Secrets and credentials must be referenced, redacted, or omitted rather than immortalized in provenance, and incidental host state should only be recorded where it is declared, observable, and useful to execution explanation or later analysis.

## Causal fact history and replica convergence

GIWRI's durable authority is an **immutable causal fact graph**, not one mutable current-state database and not one globally ordered event log.

The cross-cutting distributed-history laws are:

- **explicit happens-before:** causal order is the transitive closure of recorded ancestry, dataflow, continuation, observed-frontier, and other domain-owned causal relationships;
- **no order-by-recency shortcut:** wall-clock timestamps, UUIDv7 order, scheduler sequence, database insertion order, and merge direction do not create causal order;
- **identity-compatible convergence:** copied observations preserve identity and compatible histories converge by identity-preserving union; the fact-layer join is commutative, associative, and idempotent;
- **concurrency survives:** causally incomparable legitimate observations remain concurrent rather than collapsing through last-writer-wins;
- **integrity failure is not concurrency:** one observation identity naming two different canonical bodies fails closed;
- **facts are monotone; projections may not be:** more converged history may change a derived answer from resolved to diverged/ambiguous without retracting any prior fact;
- **non-monotone choices are explicit authority:** Promotion, reconciliation, Vigil decisions, and similar selection operations add new facts rather than rewriting the evidence they resolve;
- **views are rebuildable:** runnable frontiers, lineage state, `--why`, indexes, materializations, and EAGE analyses are projections over authoritative history.

This gives GIWRI CRDT-like convergence at the compatible immutable-fact substrate without claiming that the whole engine is one CRDT or that every projection is monotone. CALM-style monotonicity is a useful design test, not yet a formal theorem claim for the implementation.

The normative synthesis and its algebraic/model-checking obligations live in [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md).

## Workflow authoring is history-aware; execution is revision-pinned

Workflow authoring and workflow execution are separate responsibilities.

A **Grimoire** is the enduring history identity envelope for one evolving workflow. A **RitualRevision** is one immutable authoring observation within exactly one Grimoire. Its historical UUIDv7 identity is distinct from the immutable content identities it references, including the exact authored document snapshot and normalized Ritual content.

RitualRevision ancestry is strictly intra-Grimoire and is recorded intrinsically as one of:

```text
Root
Parents([...])
Unresolved
```

Later placement of an intrinsically unresolved revision is additive through `TetherResolution`; the original RitualRevision is never rewritten. Tethered/Untethered is therefore a derived ancestry-placement classification rather than mutable revision state.

A **Bloodline** is a named maintained continuation through tethered RitualRevision history. Bloodline selection is separate authority from revision authoring: immutable `BloodlineAdvance` observations select revisions against an exact observed selection frontier, while the current Scion is derived from that history. Concurrent advancement may create rival Scion claimants; named-Bloodline invocation then fails closed until succession is explicitly reconciled.

The human-readable Ritual file remains an important working projection, but it is not the sole authority for historical meaning. Project configuration references authoritative `GrimoireId` and, where desired, a default `BloodlineId`; human-readable names remain aliases/display affordances rather than history identity.

The intended editing path is through GIWRI's workflow-authoring operations so ancestry and selection intent can be recorded when known. The exact CLI vocabulary remains unfrozen. A later GUI editor should call the same structured history operations rather than maintaining a parallel model.

Raw text editing and import remain supported. GIWRI must preserve the exact authored definition before execution and must not manufacture ancestry or provenance from textual or semantic similarity. Exact-content equality establishes correspondence only. When the Grimoire is known but ancestry placement is not, GIWRI records an Untethered RitualRevision with intrinsic `Unresolved` ancestry; later evidence may tether it additively.

An exact Untethered RitualRevision may be invoked directly when explicitly selected and otherwise valid, because the workflow that runs is still pinned exactly. An Untethered revision cannot participate in a Bloodline, so ordinary named-Bloodline invocation cannot reach it until ancestry placement is resolved.

Cross-Grimoire derivation is never represented through RitualRevision parent edges. V1 represents an explicit fork through `GrimoireDerivation`, linking a source revision to the Root revision of a distinct destination Grimoire.

> **Execution may proceed from an exact pinned revision without pretending unresolved ancestry is known. It may not proceed without preserving the definition.**

> **Capture history intent when the workflow changes, not months later when analysis needs it.**

The execution kernel does not need to interpret Grimoire authoring or Bloodline reconciliation. It consumes a pinned normalized RitualRevision and records what happens.

See [`history-identity-vocabulary.md`](history-identity-vocabulary.md), [`ritual-revision-tethering-semantics.md`](ritual-revision-tethering-semantics.md), [`bloodline-advancement-semantics.md`](bloodline-advancement-semantics.md), and [`history-authority-record-shape-sketch.md`](history-authority-record-shape-sketch.md) for the accepted model.

## Core state law

> **Immutable state is shared. Mutable execution state is private. External authority is explicit.**

A source tree or prior workflow state normally enters execution as immutable content-addressed state. An action that edits existing state receives a private descendant. Sibling actions may edit the same parent concurrently without sharing writes. Mutable host filesystem state enters through Capture and leaves through Publish. Other externally observable authority available to a Waking — such as network, hardware/device access, sockets, or service/process channels — is explicit Waking effect authority and is not part of the filesystem binding algebra.

The filesystem binding algebra is defined by both origin and lifecycle:

| Binding | Initial state | Process authority | Persistence eligibility | Meaning |
|---|---|---|---|---|
| `read` | existing immutable content | read-only | none | input only |
| `edit` | existing immutable content | private writable descendant | eligible by terminal persistence policy | mutate existing logical state |
| `create` | fresh namespace | private writable | eligible by terminal persistence policy | create new logical state |
| `scratch` | fresh namespace | private writable | never | disposable execution state |

`create` is therefore not "edit plus permission to create." Both are writable: `edit` begins from inherited immutable state, while `create` begins fresh. Scratch is also fresh and writable, but its content never becomes an artifact or retained failure evidence.

Effects are not filesystem bindings. The closed filesystem algebra above describes only the Waking's private view. Waking external-effect authority is modeled separately under [`effect-authority-semantics.md`](effect-authority-semantics.md); persistent host-filesystem mutation uses engine-side Capture/Publish rather than a writable host alias. The current Runtime `network` capability is a coarse implementation point, not the final semantic granularity: future network authority is intended to admit narrower declared extents such as destination/domain/address, transport protocol, and port or port range, with the effective extent retained as part of the Waking's execution contract.

### Filesystem path scopes

Filesystem bindings compose into one ordinary process-visible execution view.

Directory scope is recursive by definition. A declaration such as:

```text
read /app/
edit /app/src/
```

means the process can read the whole `/app/` tree and receives private writable authority over the contents of `/app/src/` recursively. It may modify existing descendants and create, delete, or rename descendants within that scope. No wildcard is required for recursive directory authority.

More-specific path scopes may refine broader scopes only when their origin and lifecycle semantics are coherent. For example:

```text
read   /app/
edit   /app/src/
create /app/src/cli/
```

means `/app/` is inherited immutable state, `/app/src/` is a private editable descendant, and `/app/src/cli/` is a fresh create namespace that hides any inherited content at that narrower path.

The reverse composition is invalid:

```text
read   /app/
edit   /app/src/cli/
create /app/src/
```

because the broader create scope intentionally removes inherited `/app/src/` state, so the narrower `edit` cannot simultaneously depend on inherited content beneath it.

Equal-scope contradictions are validation errors rather than priority rules. Writable glob semantics are deferred; exact-file scopes and recursive-directory scopes are sufficient for the initial implementation.

See [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) for the normative storage, materialization, path-scope, overlap, and harvesting semantics.

## Workflow integrity and engine-private state

GIWRI does not claim to sandbox hostile arbitrary code. It does, however, have an important workflow-integrity threat model: strongly objective-driven nodes may discover that corrupting parallel state, deleting history, modifying judgment inputs, or monopolizing resources improves an apparent objective.

Therefore:

> **Engine-authoritative state is outside the delegable workflow capability space.**

Physical CAS objects, authoritative provenance/admin metadata, retention roots/claims, Interment/Resurrection administration, reclamation controls, Archive/Hydrate/Evict/Reclaim administration, and equivalent engine internals are not workflow paths or ambient Waking capabilities. A workflow binding that attempts to address one is a validation error, not an escalation opportunity.

Workflow processes receive ordinary files and directories materialized into activation-local execution views. They do not receive the Stash Vault keys or remote-storage credentials merely because an input happened to be archived.

A direct symlink, hardlink, writable mount, or other alias from a workflow-visible path into authoritative CAS storage is not an acceptable execution-view backend. Materialized or projected content must preserve the declared visibility and mutability contract without exposing engine-authoritative storage authority.

## Storage, materialization, and authority boundaries

The storage architecture separates logical identity, physical representation, authoritative record admission, and sandbox materialization without creating two immutable-content models.

> **GIWRI has one logical universe of immutable content: the CAS. RecordRegistry establishes authoritative historical standing for CAS-resident canonical record bodies under stable record identities.**

Logical semantic content identity is separate from physical storage representation:

- `ContentDigest` identifies semantic bytes/state used by graph, provenance, reuse, and canonical record-body semantics.
- `StorageObjectId` identifies an immutable physical representation.
- directory/project states use Merkle-style trees so unchanged files and subtrees can be shared among descendants;
- canonical serialized authority-record bodies are ordinary immutable CAS content;
- a logical value may move among whole-blob, chunked, compressed, packed, local, LAN, or remote immutable physical representations without changing its `ContentDigest`;
- content-defined chunking, delta packing, whole-file thresholds, and similar representation choices remain implementation decisions to be benchmarked rather than workflow semantics.

The storage system has four conceptual roles even if one physical implementation backs more than one:

1. **Logical CAS layer** — owns `ContentDigest`, Merkle structure, integrity verification, reachability/retention references, canonical immutable record bodies, and logical-to-physical representation mapping.
2. **Physical object-store adapter** — stores and retrieves immutable physical objects through a deliberately narrow backend-neutral contract.
3. **RecordRegistry** — provides transactional authoritative `RecordId -> ContentDigest<canonical-record-body>` admission and rebuildable query indexes; it is not a second canonical byte store.
4. **Materialization layer** — reconstructs ordinary files/directories from logical state for a Waking without exposing authoritative storage directly.

Physical CAS object presence does not establish authoritative history. Preserve makes content durably available; Record establishes authority through RecordRegistry admission. Every immutable CAS value directly referenced by newly authoritative records must become durably preserved before that Record may succeed.

This allows interrupted object insertion or pre-materialization to leave unreachable immutable objects without creating a half-recorded semantic result. Reclamation may later remove unreachable physical storage through dedicated administrative authority.

The storage corollary is:

> **Logical histories may branch explosively; physical storage should grow mostly with novel content.**

And, in Stash terminology:

> **“Seven hundred references to the femur remain. There is still only one femur.”**
>
> — Stash reconciliation report

See [`record-registry-semantics.md`](record-registry-semantics.md), [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md), and [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md).

### Process materialization

Ordinary workflow processes consume ordinary filesystem paths, not CAS APIs.

The portable correctness path is intentionally simple:

> **Attempt a native copy-on-write clone/reflink when available; otherwise perform an ordinary copy.**

A disposable local materialization cache may hold fully expanded ordinary files even when authoritative storage uses chunks, compression, LAN transport, or a later remote backend. The cache is reconstructable acceleration state and is never the source of historical authority.

All declared immutable inputs required by a Waking must be successfully materialized before user execution begins. Retrieval or materialization failure is an infrastructure/staging failure; GIWRI must not start the action with an accidentally incomplete declared input view.

A later storage layer may Hydrate an archived required payload from a qualifying remote store before Materialize constructs the execution view. That retrieval remains engine/storage behavior; it does not expose remote storage or CAS administration to the Waking.

A Linux-native execution-view backend is an early optimization target. It should use read-only filesystem projections and narrow private writable projections where practical so broad immutable trees can be shared cheaply while declared write authority is mechanically enforced. Mounts, namespaces, overlays, reflinks, ordinary copies, or equivalent platform mechanisms are physical implementation choices and do not participate in workflow semantic identity.

> **Materialization strategy is not semantic; the effective filesystem view is.**

## Graph dataflow and activation state

The CAS may contain enormous numbers of immutable branch states produced concurrently. Ordinary graph execution never discovers inputs by searching that storage for a producer name, pathname, newest object, or most recent completion.

> **Data flows through the graph by immutable value reference.**

Process STDIO follows the same law, and since `giwri_schema = "0.3.1"` both directions are implemented. A Summon-level `stdin = { from = "<producer>.<slot>" }` materializes one declared immutable file value as the payload's ephemeral standard input, and a stream slot — `slots.<name> = { stream = "stdout" | "stderr", limit = "<bytes>", kind = "file" | "collection" }` — finalizes a captured stream into an immutable value at the known terminal boundary. A stream no slot claims is drained into a bounded head-and-tail fragment that becomes failure evidence when the Waking fails and is dropped when it resolves, under a `diagnostic_capture` policy whose default is derived from the resolved Runtime's declared secret authority. Live inter-Waking stream dataflow and mid-Waking process resume remain explicit non-goals; live streams are never authoritative GIWRI state.

Each Activation receives an immutable resolved input set selected from its realized causal predecessors and other declared sources before reuse planning or physical execution. The same process-visible path may therefore contain different immutable content in different activations:

```text
Activation A17: /app -> TreeDigest R7
Activation A18: /app -> TreeDigest R12
```

`read` describes authority inside one execution view; it does not imply that `/app` is globally constant across the graph.

A Waking records one physical attempt. An `ActivationResolution` records the semantic values that resolved the Activation for downstream dataflow. Downstream nodes consume those resolved values, not arbitrary retained Waking evidence.

Retries preserve the exact resolved input set of their Activation. A retry cannot silently pick up newer state from another branch. Revenance creates a new Activation, resolves inputs again from its new causal position, and then undergoes ordinary exact-reuse planning.

Exact substitution is likewise distinct from content deduplication. A current Activation may be resolved from a compatible historical recorded result without a new Waking, but it still receives a current-run `ActivationResolution` whose outputs feed the current graph and whose provenance records the historical substitution source.

Retained prior evidence becomes visible to a fresh execution only through an explicit evidence/input binding. CAS presence alone never makes evidence ambient context.

Parallel branch states never merge implicitly. Combining divergent states is computation and requires an explicit merge/reconciliation operation or node.

See [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) for the normative dataflow, retry/reuse, Capture, Preserve, Record, Materialize, and Publish semantics.

## Capture, Preserve, Record, Materialize, and Publish

GIWRI reserves five distinct state-transition verbs:

- **Preserve** — make selected immutable semantic values durably available under their content identities.
- **Record** — establish authoritative immutable historical facts/references.
- **Capture** — observe mutable filesystem state, canonicalize and preserve it as immutable content, and record the Capture observation. Capture composes preservation and recording and may be used standalone without a Ritual.
- **Materialize** — project immutable content into a private Waking execution view.
- **Publish** — apply selected immutable content to an external mutable filesystem such as the ordinary project root. Publish is an explicit effect and is implied by neither preservation nor recording.

The mutable project root is therefore a working projection, not authoritative workflow state. A long-running workflow may Capture project state `R0`, generate and compare thousands of immutable descendants, and only optionally Publish a selected result back to the live project root.

Publish must support a safe create-only mode and preservation-first merge/force semantics. Merge Publish captures the current destination, computes a merge from preserved immutable operands, preserves the merged state, records the merge result, and only then applies it to the mutable destination. Force Publish bypasses reconciliation but **does not bypass preservation**: state that GIWRI would overwrite or delete must become recoverable immutable GIWRI state before it becomes unreachable from the live root.

Entirely disjoint destination-only files need not be deleted by ordinary force publication; they may remain and become part of a later Capture. A future stronger clean/prune operation would require separate explicit authority.

The existing term **Resurrection** remains reserved for reopening logically interred history; it is not a synonym for Publish.

## Retention, residency, Archive, and Hydrate

GIWRI distinguishes four orthogonal storage/lifecycle questions:

1. **logical liveness** — is a logical object/lineage `LIVE`, `INTERRED`, or unresolved/ambiguous?
2. **payload-retention obligation** — must payload bytes remain recoverable somewhere, and under what durability constraints?
3. **per-store residency policy** — does this installation/store want the payload resident here?
4. **observed physical placement** — which stores currently have verified copies?

> **Logical liveness, payload-retention obligation, per-store residency policy, and observed physical placement are not one state machine.**

Interment/Resurrection are logical history operations. They are not storage-tiering operations. An Interred dataset may still have an active retention claim because raw data remains scientifically important for audit or later reanalysis.

Retention claims are identified obligations that may coexist and converge across replicas. Releasing one claim must not silently cancel another independent claim.

A future authority replica may be **authority-complete but payload-sparse**: it has enough history/provenance to understand the project while cold retained payload lives on qualifying remote object stores.

The generic physical verbs are:

- **Archive** — establish policy-satisfying durable non-local/archive placement;
- **Hydrate** — retrieve and verify archived payload into a physical store;
- **Evict** — remove this store's copy while preservation remains satisfied elsewhere;
- **Reclaim** — remove physical data no active preservation obligation requires this copy to satisfy.

GIWRI reserves **Embalm** as the user-facing archive-and-optionally-evict metaphor and **Exhume** as the user-facing Hydrate metaphor.

Archive/Embalm is preservation-first. If remote providers do not respond, integrity verification fails, or the configured retention policy (for example a required durable-copy count) cannot be proven satisfied after local eviction, the operation fails and the local source payload remains.

> **Absence is not a deletion event.**

History synchronization may converge liveness and replicated retention intent. It must not interpret one replica's physical absence as an instruction to delete a remote copy, nor force every replica to have identical residency.

Minimal V1 does not need remote object stores, Archive/Hydrate, Embalm/Exhume, or distributed retention claims. It must preserve abstraction boundaries so adding them later does not redefine `ContentDigest`, Waking semantics, Materialize, Interment, or authoritative history.

See [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md) for the normative lifecycle/storage model and [`interment-resurrection-convergence.md`](interment-resurrection-convergence.md) for logical retirement/reconciliation.

## Terminal harvesting, preservation, and authoritative recording

A Waking executes against private state. In-progress filesystem contents do not progressively become authoritative artifact state.

The ordering is:

```text
Waking executes privately
        |
Waking becomes terminal
        |
terminal outcome is classified
        |
persistence policy is evaluated
        |
eligible edit/create state is harvested
        |
immutable content is preserved
        |
authoritative immutable result record is recorded
```

Binding type determines what is eligible to cross the sandbox/CAS boundary; terminal persistence policy determines which eligible state is actually retained for that outcome.

- `read` content is input and is not preserved again merely because it appeared in the execution view.
- `edit` and `create` state may be retained according to success/failure/result policy.
- `scratch` content never enters the harvest candidate set.
- external `effect` state is outside ordinary CAS harvesting and requires explicit effect semantics.

> **Preserve makes selected terminal values durable; Record makes terminal facts authoritative. Neither means successful execution.**

A failed Waking may therefore preserve useful immutable evidence and record its terminal facts without resolving its activation successfully. Retries add new immutable attempt evidence rather than overwriting prior Waking results.

## Planning, execution, and reclamation

These authorities remain deliberately separate:

> **Planning decides what should happen. Execution changes workflow state. Lifecycle/storage administration decides what may be retired, archived, evicted, or reclaimed. None inherits the authority of the others.**

Invalidation may declare state unusable; it must not itself mutate the state being invalidated.

Scratch cleanup is part of activation execution semantics. Durable-history Interment, retention mutation, Archive/Embalm, Evict, and Reclaim are not.

> **A workflow may declare disposability; it may not perform historical or physical-storage administration.**

Reclamation occurs only through dedicated engine/administrative commands and APIs. Retention claims, logical Interment, physical placement, and unreachable-object collection are distinct operations.

## Project state, configuration, and Git coexistence

GIWRI must coexist cleanly with repositories that already use Git and with agent harnesses that assume Git is present. The near-term architecture therefore gives Git and GIWRI distinct ownership domains rather than allowing both systems to mutate the same live state opportunistically.

The central rule is:

> **Workflow execution does not mutate the project root by default. The live project root is external mutable state and therefore an explicit effect.**

A normal workflow Captures project content into GIWRI-owned immutable state, executes against private descendants and newly created artifacts, and crosses back into the live project root only through an explicit Publish effect.

Conceptually:

```text
live project root
    |
    | Capture
    v
GIWRI immutable state
    |
    +-- private descendant A
    +-- private descendant B
    +-- private descendant C
             |
             | explicit Publish effect
             v
       live project root
```

### Project and project-instance state

A GIWRI **project** is defined by tracked, portable configuration at the project root. The default project configuration file is:

```text
giwri.toml
```

The directory containing `giwri.toml` is the GIWRI project root unless an explicit invocation selects another root.

Runtime and project-instance administrative state lives under an untracked engine-owned directory at that root:

```text
project/
├── .git/                     # Git-owned when present
├── .giwri/                   # local GIWRI instance state; not source-controlled
│   ├── store/                # durable authority: everything here is load-bearing
│   │   ├── objects/          # the local physical object-store adapter
│   │   │   └── <domain>/<xx>/<rest>
│   │   ├── incoming/         # staging for an in-flight preserve; orphans here are valid residue
│   │   ├── registry.giwri    # the durable RecordRegistry: RecordId -> ContentDigest
│   │   └── registry.lock     # advisory lock writers hold per write so readers copy the registry between writes; holds no data
│   ├── materialized/         # disposable: derived, rebuildable, safe to delete wholesale
│   │   └── expanded/
│   │       └── <physical identity>/      # one directory per expanded value
│   │           ├── value                 # the expanded bytes; used only after they verify against the digest
│   │           ├── incoming-<pid>-<n>    # a staged value, renamed into `value`; residue is removable
│   │           └── retired-<pid>-<n>     # a bad node moved aside before removal; residue is removable
│   └── cache/                # reusable cache bindings, one directory per authored cache name
│       └── <name>/           # outside the CAS; `giwri cache list|prune|clear` manage it
├── giwri.toml                # tracked project configuration, including Capture boundaries and Grimoire/Bloodline bindings
└── ...
```

The three-segment object path is a physical-naming convenience and carries no semantics: the digest domain, a two-hex-character shard taken from the first digest byte, and the remaining hex as the file name. Logical content identity does not depend on it, which is the property that lets a different `PhysicalObjectStore` adapter hold the same values under an entirely different arrangement.

The split between `store/` and the rest is the one part of the layout worth relying on: `store/` is authority and losing it loses history, while `materialized/` holds only materialization output derived from `store/` and `cache/` holds the tool-owned state of `cache` bindings. Either may be removed at any time. The materialization cache lived at `cache/` until 2026-12-10. A checkout from before then removes its leftover `.giwri/cache/expanded` and `.giwri/cache/incoming` by hand, once; nothing migrates them.

`.giwri/lore/{revisions,rituals,snapshots}` was the transitional Milestone-1 JSON layout for definition history. **Nothing writes it, and nothing reads it.** History now lives in the ordinary CAS and RecordRegistry above. The one-way `giwri ritual migrate` importer that once read the retired tree is deleted by owner decision on 2026-09-09 — see [`definition-revision-store.md`](definition-revision-store.md).

Execution workspaces are deliberately **not** under `.giwri/`. View assembly refuses any view that resolves into the engine-private root, so materialized execution views are assembled outside it.

The exact `.giwri/` internal layout is engine-private and may evolve. Workflows may not address these paths merely because they are physically below the project root: the engine excludes `.giwri/` from Capture unconditionally, view assembly proves no assembled path aliases into it, and the sandbox makes its absence operating-system truth rather than policy.

A clone or Git worktree may share the same tracked `giwri.toml` while having a distinct local GIWRI project-instance identity, execution history, residency state, and administrative context. Persistent project-instance identity must therefore not depend only on filesystem path, Git remote URL, or current branch name.

### Portable/local V1 and later shared-machine storage

V1 is **portable/local**. A project carries the CAS and RecordRegistry authority closure needed to interpret and execute its configured state without requiring a machine service. A Grimoire is portable history identity consumed by projects; it is not owned by the project merely because one project currently carries a local copy of its observations.

Portable/local operation means:

- cloning/exporting the required GIWRI state can produce a self-contained project history closure;
- local reclamation and residency policy do not require a machine-global authority service;
- copied authoritative observations reconverge by stable record identity;
- project configuration continues to reference authoritative Grimoire/Bloodline IDs rather than storage paths;
- a project remains interpretable when moved to another machine with its required portable closure.

A later optional **shared-machine replica/cache** may synchronize participating projects, share indexes, and deduplicate physical content across one machine. That mode is a deployment/storage topology over the same logical CAS and RecordRegistry semantics, not a new authority model. Projects must remain independently exportable/materializable, and GIWRI must never make Grimoire identity depend on whichever machine currently hosts a shared replica.

The exact machine service/database topology, admission protocol, synchronization behavior, and shared-index/cache implementation are deliberately deferred until the portable/local implementation is working and measured.

### Capture boundaries

GIWRI Capture semantics are not identical to Git tracking semantics.

`.gitignore` answers whether Git should normally track a path. Which paths participate in GIWRI project Captures is answered by **`giwri.toml` alone**: inclusion and exclusion rules live in the tracked project configuration as one explicit, inspectable source of truth. There is deliberately no separate ignore file. A magically discovered `.giwriignore` would split Capture authority across two sources with a precedence rule, and its name would promise full `.gitignore` matching semantics — cascade, negation, ordering, re-inclusion — that GIWRI would then have to either implement wholesale or diverge from surprisingly. If pattern lists ever grow enough to justify a separate file, `giwri.toml` may later gain an explicit reference to one; that would be an additive change, not a discovery convention.

Because Capture rules are part of `giwri.toml`, they participate in the effective non-secret configuration snapshot like any other project configuration.

GIWRI must always exclude its own `.giwri/` engine state and must never Capture Git's `.git/` administrative state as ordinary project content, regardless of configuration.

For Git-backed projects, Git metadata may inform sensible Capture defaults, but the semantic input set must remain explicit and inspectable. A useful default is tracked working-tree content plus current tracked modifications, with untracked or Git-ignored content included only when selected by GIWRI configuration or workflow input rules. Local datasets, generated assets, secrets, or other ignored files must not silently become semantic inputs merely because they exist below the repository root.

### Git is provenance and integration, not GIWRI state identity

GIWRI should understand Git when it is present, but Git repositories, branches, records, indexes, worktrees, and object databases are not GIWRI's internal state model.

When Capturing from a Git-backed project, GIWRI should record useful Git provenance such as:

- starting record when available;
- current ref or detached-HEAD state when meaningful;
- tracked modifications and dirty-state summary;
- relevant index/submodule/LFS information where useful and observable.

These observations explain where a Captured state came from. They do not replace GIWRI content identity.

`ContentDigest` continues to identify the actual semantic content Captured into GIWRI. Two different Git repositories or records that materialize the same declared content may therefore produce the same GIWRI semantic content identity.

A Git branch changing after a run begins cannot retroactively change the Captured GIWRI state used by that run.

### Git-aware private execution views

Many coding agents reasonably expect commands such as `git status`, `git diff`, `git log`, and `git show` to work. GIWRI should not solve this by exposing mutable access to the live repository's `.git` directory.

A future Git-aware execution-view backend may provide Activation-private Git metadata while reusing immutable Git history where safe. For example, an implementation may reuse or reference immutable Git objects while giving each Activation private mutable HEAD, index, refs, and working-tree state.

The semantic requirement is:

> **Git mutations performed inside a private workflow execution view must not mutate the user's live Git repository unless an explicit Git/project-root effect was declared.**

Git worktrees, alternates, synthetic repositories, or other techniques may be useful implementation mechanisms, but none define GIWRI semantics.

GIWRI does not claim this is a hostile-code security sandbox. The boundary is a workflow-integrity design: ordinary workflow capabilities should not hand agents the mutable repository metadata that would let a routine `git reset`, branch deletion, record, or checkout clobber unrelated live development state.

### Publication back to the project root

Mutating the live project root is useful and will be supported intentionally rather than left to ad hoc shell escapes. This is the **Publish** verb defined in [Capture, Preserve, Record, Materialize, and Publish](#capture-preserve-record-materialize-and-publish); the rules below describe its project-root behavior.

Publish may be exposed as a built-in action or dedicated command, but it does **not** create a privileged semantic node role. It remains an ordinary GIWRI action whose contract includes an explicit project-root or Git-repository effect and whose implementation enforces publication safety.

Publish should support destinations such as:

- the current working tree;
- a new Git branch;
- a new Git worktree;
- another explicitly selected filesystem target.

The default safety rule is optimistic concurrency against an expected preimage.

If a run Captured live state `A` and produced descendant `B`, but the live project has independently moved to `C`, GIWRI must not silently replace `C` with `B`.

At minimum, a Publish operation should:

1. record or identify the expected source/preimage used to construct the candidate;
2. compare the live destination against that expectation;
3. apply directly only when the destination is compatible;
4. otherwise refuse safely or enter an explicit reconciliation path;
5. never silently reset, revert, discard, or overwrite unrelated live Git/worktree changes.

A later Git-aware publisher may use three-way reconciliation with `A`, `B`, and `C`, or may Publish `B` into a new branch/worktree instead of touching the current checkout.

Commands that intentionally mutate live Git state—such as record, reset, checkout/switch, ref mutation, branch deletion, or push—are external effects when they target the real repository. Merely running a similarly named command inside an isolated private Git execution view is not.

### Git worktrees and future shared object caches

Git worktrees fit the project/project-instance model naturally. Multiple worktrees may share Git history while each maintains independent `.giwri/` run history and retention roots.

GIWRI may use shared immutable physical content across project instances without coupling their logical identities or administrative histories. This may occur through the later shared-machine storage mode or through implementation-specific immutable sharing. Shared physical bytes never imply that one project owns another project's history.

GIWRI may also use Git worktrees as one execution-view or Publish backend where they are a good fit. This must remain an implementation choice rather than the semantic definition of branching, identity, or history inside GIWRI.

### Long-term VCS direction

GIWRI's immutable trees, branching descendants, provenance, diffs, publication boundaries, large-artifact support, and reconciliation needs overlap with capabilities traditionally provided by version-control systems.

It is plausible that GIWRI may eventually subsume some or all source-history needs for workflows that choose to use it that way. That is a long-term architectural possibility, **not a V1 objective**.

The near-term rule is:

> **Integrate with Git deliberately without making Git necessary to GIWRI's internal state model, and avoid assumptions that would prevent GIWRI from growing richer history/publication capabilities later.**

## Generic action contract

The eventual shell-action contract is:

> `command + declared semantic inputs + selected Runtime + output/result contract + reuse policy = GIWRI action`

GIWRI hashes what the workflow can name and records what it can observe. It does not claim the declared state exhausts reality.

Reuse policy distinguishes exact substitution from never-reuse execution. Arbitrary shell actions should begin conservatively with `reuse = never` unless a stronger contract is deliberately declared. Evidence-based substitution is deliberately not in the first durable schema.

### Exact reuse

`reuse = "exact"` is the **author's determinism assertion**: this Summon's result is a function of its process-visible execution contract and of nothing else. There is no second flag. `never` remains the settled default.

The **reuse key** is one canonical digest over that contract and over nothing else: the pinned argument vector; the selected Runtime's authored name→value environment; the resolved input set, per input its content identity, target path, and access; the declared standard-input value when one is declared; the declared result contract, per slot its adapter and kind; the Runtime's secret **requirements** — reference, delivery form, destination, never a value; the effective envelope's composed visibility scopes, network authority, wall-clock ceiling, and per-stream semantic ceilings; and the provider's own strong identity for the userspace realized.

Everything else is out, and each exclusion is load-bearing. Secret **values** never enter: a digest over a credential is an oracle for it. Mechanism never enters: no host path, no materialization strategy, no realization record identity, so moving where the engine materialized a value cannot perturb reuse identity. Metadata, principal, timestamps, retention policy, `diagnostic_capture`, `ambiguous_retry`, attempt coordinates and fault-locus coordinates are all outside it. So is `reuse` itself, which is not process-visible; source eligibility filters on the declared policy every Waking separately records.

A key exists only for a **strong** realization identity. A provider that cannot say which userspace it realized yields no key and therefore no substitution, because the engine never strengthens a provider's claim.

**Source eligibility.** A prior result may be substituted only when its `Waking` recorded an equal key, declared `reuse = "exact"` itself, ran under kernel-enforced isolation, resolved its Activation, and every slot value it exposes is still present in this store. A retry never substitutes, whatever the store holds.

**Distinct bodies under one key are evidence, not an integrity failure.** A key is a claim about a program rather than a record identity, so the same-identity/different-body law does not apply to it. When eligible sources hold different values, the engine keeps every one of those facts, selects the source whose record identity spells lowest in the one canonical `kind:uuid` spelling — an arbitrary deterministic total order, explicitly not a chronology — and records how many *distinct* slot-value vectors it chose among. A witness count above one is recorded evidence that an `exact` assertion was false.

A hit resolves the Activation with a current-run `ActivationResolution` whose `basis` names the source resolution rather than an attempt. A `ReuseDecision` records what was decided and why, minted exactly where no other family can state it: every hit, and every `exact` miss. `reuse = "exact"` on a Summon whose resolved Runtime grants external-effect authority is a located validation error, because substituting would silently withhold an effect the author asked for.

Ambiguous recovery is separate from ordinary retry policy. A known terminal `WakingResult` follows the Summon's ordinary retry rules; a durably authorized Waking with no authoritative `WakingResult` follows `ambiguous_retry = safe | unsafe`, defaulting to `safe` when no Waking external-effect authority is granted and `unsafe` when any is granted. Today that authority is the effect-capable capability set of the resolved Runtime; future typed Waking-effect interfaces join the same set. Filesystem bindings do not participate. See [`effect-authority-semantics.md`](effect-authority-semantics.md) and [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md).

### Runtime, environment, and secrets

A **Runtime** is the reusable execution environment and ambient authority a Waking is realized from. Runtimes are declared once at Ritual scope and selected by name; capabilities, non-secret process `env`, and secret requirements live **exclusively** on the Runtime definition, while the per-call-site contract — bindings, outputs, reuse, retry, `timeout` — stays on the Summon. A Summon selects a Runtime and never narrows or extends one, so the least-authority idiom is declaring more environments rather than qualifying one per call site.

The layer keeps two facts apart. The **Runtime definition** is authored and deterministic, and carries a content-derived identity that the pinned Ritual definition fixes. The **Runtime realization** is executable userspace obtained on an executor, and is physical Waking provenance: obtaining it is externally observable work, so it is authorized by a `RuntimeResolution` record before it happens and settled by a `RuntimeResolutionResult` afterwards, and every Waking names the successful result it actually used. A provider refusal therefore stops before any Waking exists, while still leaving evidence that the attempt occurred.

> **The definition says which environment. The realization says which userspace actually ran.**

Because the second may vary between Wakings wherever the pinned definition permits a mutable source, a changed realization is a changed execution envelope — recorded rather than collapsed, and consequential for fault locus and later reuse reasoning alike.

The process environment is **constructed, not inherited**: a payload receives what the Runtime's authored `env` and the provider's own contribution compose to, and nothing else. Secrets are ephemeral runtime injections rather than graph values: the Runtime names which engine-private credential it requires and through which adapter it arrives, resolution happens under Waking authority through an engine-private source, and durable provenance retains identity, delivery form, and outcome but never a value.

Realization composes with the sandbox rather than replacing it. Kernel confinement is recorded separately on the Waking, so a weak realization inside a strong sandbox is described truthfully as exactly that. See [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md).

### The hermetic provider layer

Three providers sit behind the realization boundary, and which one runs is read off the pinned definition alone: a Runtime that declares no `source` is realized by the **bootstrap** provider against ambient host userspace, one that declares `source = { oci = "<reference>" }` by the **OCI** provider, and one that declares `source = { nix = "<installable>" }` by the **Nix** provider. The selection reads the source's tag and never its contents, which is the shape the second hermetic tag joined at: Milestone 2.3 added a line to that rule and changed nothing else about it.

The OCI provider composes mature tooling at a narrow interface — a distribution client and a layer-application library — rather than reimplementing registry protocols, layer formats, whiteouts, or indexes, and it launches no container. What GIWRI owns around it is the part that makes the composition evidence-bearing:

- **The cache is GIWRI's, not the tool's.** Blobs and materialized root filesystems live under an engine-private root, named by digest, published by writing a temporary file or directory beside the final name and renaming it into place, and trusted only after being re-hashed against the digest that names them. Interrupted residue is swept opportunistically at provider startup, because the composed tooling leaves partial files behind and never returns for them. Reclaiming *complete* entries is a retention question and is deferred rather than decided inside an adapter.
- **The identity is the platform manifest's, always.** A multi-platform reference carries two immutable digests and they are different claims: honouring an authored digest means resolving to it or failing, while *identifying* what was obtained means naming the one manifest a specific host actually got. The index digest is retained beside the identity as provenance, never as the identity, because two architectures resolving one index did not run the same userspace. A platform that does not match the executing host is refused at resolution rather than adopted, and only a strong identity may support an equivalence claim between two Wakings.
- **Resolution is replay-defensible without qualification.** Every write on the path is either content-addressed and verified or a local tree destroyed and rebuilt, so an interrupted `RuntimeResolution` is retried by re-running the identical operation. It never consults the Summon's `ambiguous_retry`, which governs Wakings and never provider work. Replay safety is not digest stability: retrying a mutable source may truthfully yield a different realization, and the Waking that follows records the one it used.
- **Adoption of image metadata is deliberately narrow.** The image config's `Env` becomes the realization's provider-default environment contribution, composing beneath the Runtime's authored `env`. `Entrypoint`, `Cmd`, `Volumes`, `WorkingDir`, and `User` are read by nothing: GIWRI's authored command decides argv, the execution view decides the working directory, no mount is synthesized, and unprivileged extraction flattens image ownership anyway.
- **Projection composes with the sandbox rather than replacing its root.** The realization's userspace is bound read-only beneath the engine-constructed private root before anything else, with GIWRI's own facilities excluded from the projection rather than mounted over it, and an arrangement that cannot be built is refused before launch rather than discovered halfway through. The development `Unsandboxed` implementation refuses a projection outright: running a hermetic Runtime against the host's own `/usr` would make the recorded realization a fiction.

The Nix provider is the second hermetic one, and its physical shape is deliberately unlike the first: no root filesystem, no image, no layers — an immutable store closure plus the realized output's own executable environment. GIWRI composes four ordinary invocations of `nix` and `nix-store` and implements no evaluator, closure engine, lock semantics, or synthetic FHS. Its userspace reaches the sandbox through the same projection contract, stated one read-only projection per closure member at the member's own native absolute path, because that is where everything in that closure was built to look for its neighbours; the store directory itself is never a target, since binding it would carry every unrelated package on the executor into every Waking. That took no new sandbox mechanism, which is the neutrality claim arriving as a result rather than as an assertion.

- **The identity is the realized output store path, and the closure is not identity.** A store path is provider-native immutable identity rather than an executor-local handle; the closure is the list of what to project, so the durable result records its *size* and never its members. Nix's own `system`, the tool's version, and which layer of the tooling search answered are retained beside it as provenance.
- **The tooling is located, never taken from `PATH`.** An operator override, then the installed profiles in order, then nothing; `nix-store` comes from the directory the located `nix` came from, because the two are halves of one installation. The path is host-local and not durable; which layer answered is. A host with no Nix refuses and names every path it probed, which is the one place a durable refusal deliberately carries executor-local paths — there is no realization for them to be handles of, and an operator who cannot see what was probed can only guess.
- **The child's environment is composed rather than inherited.** `NIX_CONFIG` alone could replace substituters and disable Nix's own sandbox, so an inherited environment would be a second, unfrozen command surface. The child starts from nothing and receives `HOME` and `NIX_SSL_CERT_FILE` and nothing else. `PATH` is scrubbed with the rest, which bounds the V1 contract to the inputs Nix fetches in process and makes an external-fetcher input fail loudly in evaluation rather than quietly.
- **A cache credential stops at Nix.** GIWRI holds none and passes the tools no authentication; a host states its own in Nix's configuration, reached through the one home directory this engine passes on. The transport reads the child's standard error at no point, so a refusal detail is composed entirely of GIWRI's own words — the code, the invocation it built, the status it read — and a credential-bearing substituter URL Nix echoes back reaches no record. What an operator loses is the tool's own explanation, which is deferred rather than filtered.
- **The environment contribution is read off the realized output alone.** `PATH` into the realized output's `bin`, composing beneath the Runtime's authored `env` under the same rule OCI's config `Env` follows. **[Revised 2026-12-04]** When the output contains nixpkgs' `cacert` bundle at `etc/ssl/certs/ca-bundle.crt`, `SSL_CERT_FILE` and `NIX_SSL_CERT_FILE` point at it too, beneath the authored `env` like `PATH` (`docs/runtime-environment-and-secret-semantics.md` §4.1). Nothing else is contributed, and a closure carries no `/etc`, so a store-shaped payload validates TLS against an anchor it ships and resolves no names.
- **Replay is defensible for the path V1 contracts for, and says so.** A `SIGKILL`ed substitution replayed by the ordinary path onto the identical output with no reconciliation. A signalled tool and one ended at this engine's hour-long invocation ceiling are each their own refusal code rather than an ordinary failure, because neither refused anything. Interrupted long *local* builds are Nix's behaviour rather than GIWRI's and stay openly unmeasured. Either way a resolution with no result proves no payload ran, and never reaches a Summon's `ambiguous_retry`.
- **[Added 2026-12-04] A package set is a second Nix source form.** `source.nix = { nixpkgs = "<revision>", packages = [...] }` is rendered by GIWRI into a plain expression from a fixed template, preserved to the CAS, written under `.giwri/runtime/nix-inputs/`, and built with `nix build --file`; the nixpkgs pin is prefetched on first use and read back from history afterwards, and the result names the preserved input on success and refusal alike. GIWRI states `--extra-experimental-features` itself ([`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §4.1).

Provider neutrality is the point of the second one, and it is measured rather than asserted: one authored workload said twice, differing only in `source`, is driven through admission, resolution, realization, executor-local reuse, and the sandbox specification by a single function generic over the provider — with the enumeration of what legitimately differs closed and asserted, and four layers that could each have inferred that an image and a closure are one environment each measured not to. The identifier scan that holds the executor to a provider-neutral vocabulary covers the sandbox crate too, so the next module that learns a packaging ecosystem's physical model fails by name.

## Dependency and control graphs

GIWRI separates four related representations/relations:

1. **Authored/pinned definition** — declares executable templates, expansion sites, and permitted connectivity.
2. **Artifact dependency graph** — acyclic causal dependencies. Cycles are invalid chant circles.
3. **Workflow control graph** — may contain deliberate bounded recurrence and declared mapped expansion sites.
4. **Realized activation/provenance graph** — historical and always acyclic because each activation, expansion instance, and Waking has distinct historical identity.

A declared expansion site may consume a preserved finite collection and create finite mapped activations of an already-declared Summon. Expansion changes runtime cardinality and bindings; it does not mutate the pinned definition or invent connectivity.

Declared dependencies use one directed producer→consumer relation with optional value bindings (producer output slot → consumer target path and access). Control is **consumer-declared admission** (pull): a Summon never names its consumers. Each Summon declares its inputs and, where it needs one, a `when` condition over other producers' recorded outcomes, dispositions, or loop exhaustion; a loop entry also declares `max_visits` and `again`. Whether a Summon runs is a deterministic function of recorded immutable facts, so any coordinator computes the same admission.

A resolved Activation carries one engine-defined terminal **disposition** and a canonical **set** of ritual-authored **outcomes**. Different labels may hold at the same time. Consumers query outcome-set membership independently; an OR over same-classifier labels admits a consumer once. A current-occurrence conditional required input is selected or proven absent from a completed classifier's outcome set in the reader's exact visit. Such a read must never substitute a producer result from an earlier visit when the current one was excluded or failed. An ordinary optional input keeps its bounded causal-latest behavior. A Summon that is never admitted has no Activation: there are no synthetic `skipped` Activations. The [conditional-outcome semantics](conditional-outcomes-and-causal-eligibility.md) control outcome sets and conditional inputs, the [candidate record contract](conditional-admission-record-freeze.md) specifies their persistence requirements, and the [consumer-admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) states the graph, loop, cohort, and quiescence model.

Immutable input bindings of one Summon have disjoint targets: validation refuses two inputs whose targets are identical or nested (`overlapping_input_targets`), whatever their values. Divergent trees are never implicitly merged; reconciliation is ordinary explicit computation over values bound at distinct targets. See [`control-execution-semantics.md`](control-execution-semantics.md).

A retry is another attempt at one activation. A **revenance** is a new semantic visit.

The operational distinction is important:

> **Retries execute again. Revenances revisit.**

A retry is another physical Waking of the same unresolved Activation and therefore cannot be satisfied by exact substitution. A revenance creates a new Activation when bounded control returns to a Summon; that new Activation resolves a fresh input set, undergoes ordinary reuse planning, and may resolve from a compatible recorded result without any new Waking.

Graph definitions are intended eventually to be reusable components whose internals remain visible to the global scheduler, cache, provenance, and gate machinery.

## Fault injection execution boundary

Fault campaigns are execution overlays rather than mutations of the ordinary functional Ritual definition. The first fault-engine version, planned after the minimal V1 release boundary, is intentionally narrow: **injected faults target physical Wakings**.

Reuse planning therefore precedes Waking-scoped intervention assignment. If a new Activation resolves through exact substitution, no Waking exists and no Waking-level fault decision is evaluated. A retry necessarily creates another Waking and receives another retry-coordinate intervention decision. A revenance creates a new Activation and receives a new revenance-coordinate fault decision only if that Activation actually requires physical execution.

Deterministic fault assignment must be based on the complete effective execution envelope presented to the sandbox before the fault is applied: command and arguments, semantic inputs, filesystem bindings and visibility scopes, mapped bindings, output/result definitions, capabilities, network/effect permissions, relevant resources/runtime contracts, and any other declared value that changes what the Waking can observe, access, execute, or produce.

Historical identity and descriptive metadata do not belong in that locus merely because they identify the observation. `GraphInstanceId`, historical Activation/Waking UUIDs, scheduler order, Servitor identity, timestamps, run titles, tags, study/control/treatment labels, mnemonics, and unrelated graph structure must not perturb an otherwise unchanged fault assignment.

Retry and revenance coordinates **do** participate because they are semantic coordinates of deliberately repeated execution. Randomness must be addressable from stable semantic coordinates rather than consumed from a global PRNG stream or graph-order counter, so changing concurrency or unrelated graph structure cannot shift decisions elsewhere.

The seed, derivation/PRNG algorithm version, policy revision, effective execution-envelope fingerprint, retry/revenance coordinates, and realized intervention must be preserved as typed provenance. Injected outcomes must remain distinguishable from organic failures.

The complete normative requirements and conformance fixtures are in [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md).

## Authority, requests, and human judgment

Authority narrows through delegation. A nested component may receive a subset of its caller's permitted envelope; it may not silently widen it.

GIWRI does **not** define a generic escalation request operation. A command that determines it needs additional authority, budget, review, clarification, or other judgment expresses that fact through its ordinary declared result values and outcomes. Consumers that declared a condition on that outcome, such as a Vigil or another ordinary computation, are admitted; an outcome nothing consumes ends as a terminal leaf.

> **The dead may petition the living. They may not license themselves.**

The petition is workflow data, not engine authority. A Vigil consumes the declared request/evidence and records a human-selected declared outcome. It does not mutate the authority of an already-authorized Waking. Any later Waking runs under the authority and execution contract declared for that later Summon/Activation.

Engine-reserved authority remains ungrantable by workflow computation or Vigil choice. A workflow can record declared outcomes that admit declared consumers; it cannot manufacture a new authority class at runtime.

## Human gates and attention

A future **Manual Gate** durably suspends workflow progress until structured human input arrives. In lore, the suspended state is a **Vigil**. No worker process should remain alive merely because human judgment is pending.

The **Bell Tower** is a separate future attention system:

- causal history/event view: what happened;
- Bell Tower: what deserves attention;
- request value + Vigil: what human judgment or material input is requested; any later authority comes from the declared execution contract of the consumer it admits.

Delivery mechanisms must remain pluggable and non-authoritative.

> **The Bell Tower may fail to ring. It may not change what happened.**

A later daemon may deliver attention events or service waiting/scheduled work, but the daemon is not a V1 requirement and must not become the semantic source of truth.

## Post-execution residue and crashes

A future lifecycle hardening rule is:

> **An action is not finished until its declared effects are recorded and its residue is either gone or accounted for.**

Process exit is not necessarily action completion. Child processes, sockets, mounts, leases, devices, temporary services, and other activation-owned resources may need quiescence accounting.

Crash evidence must never masquerade as successful state. Core dumps are disabled by default because they are large and sensitive; later policies may opt into metadata, minidump, or core capture.

A GIWRI crash before an authoritative terminal result is recorded leaves the Waking unresolved/interrupted rather than half-successful. Physical immutable objects written during an interrupted harvest may remain unreachable and reclaimable; their mere presence does not establish Record. If the Waking had authority over external mutable reality, recovery treats the missing result as ambiguous and applies the effective `ambiguous_retry` policy rather than inferring whether the command's effects occurred.

Durability follows the frozen ordering: required immutable content is Preserved durably before authoritative records may name it; a Waking is durably Recorded before user code may spawn; explicitly atomic authority groups are visible all-or-nothing through RecordRegistry recovery. See [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md).

## V1 boundary

Minimal V1 is the release after Milestone 4 in [`roadmap.md`](roadmap.md). It proves:

- static artifact causality and stable identity;
- generic shell actions;
- immutable-value dataflow with reconstructable Activation input resolution;
- `WakingResult` and `ActivationResolution` as separate execution/result roles;
- exact reuse that resolves current Activations without conflating content deduplication with execution substitution;
- resolved `read/edit/create/scratch/effect` execution-view semantics;
- exact-file and recursive-directory binding scopes with deterministic overlap validation;
- private execution views;
- one logical CAS/Merkle identity model for all immutable content, including canonical authority-record bodies;
- at least one simple immutable physical object-store adapter behind the storage abstraction;
- a backend-neutral `RecordRegistry` with one conforming portable/local adapter;
- portable/local authority closure under tracked root-level `giwri.toml` project configuration, including authoritative Grimoire/default-Bloodline bindings and Capture boundaries;
- ordinary workflow execution cannot mutate the live project root;
- Git metadata, when present, is captured as provenance rather than used as GIWRI content identity;
- portable local materialization with reflink/clone fast path and ordinary-copy fallback;
- standalone Capture of mutable project state into immutable history;
- explicit Publish of selected immutable state to a mutable project root, including preimage/divergence checks and preservation-first safe/merge/force behavior at the semantic boundary;
- ungrantable engine-private namespaces, including lifecycle/retention/reclamation administration;
- terminal classification, persistence-policy harvesting, and authoritative immutable Waking-result Record;
- deterministic provenance/events and `--why`;
- finite `EffectiveResourceCeilings` inside each Waking's effective execution envelope, with execution-machine admission and Servitor scheduling treated as a later separate design;
- conservative dedicated local reclamation with retention logic separate from Interment;
- preserved finite collection values, declared mapped expansion, authoritative membership, per-occurrence mapped Activations, and gather/completion semantics using the ordinary Activation/Waking/reuse machinery.

A static-only executable bootstrap is acceptable during implementation, but it is not the V1 release boundary. The mapped collection/occurrence/gather semantics are frozen in [`control-execution-semantics.md`](control-execution-semantics.md), [`gather-population-record-encoding.md`](gather-population-record-encoding.md), and [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md), while runtime mapped expansion is deliberately implemented late as Milestone 4.

Minimal V1 does **not** require general cyclic control, graph composition beyond the minimal Alcove slice of [`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md) §11, human gates, Bell Tower delivery, a daemon, rich residue enforcement, core dumps, writable globs, content-defined chunking, delta packing, remote/LAN/cloud object-store adapters, shared-machine synchronization, rich private Git-repository emulation for every execution view, GIWRI-native replacement of Git, Archive/Hydrate, Embalm/Exhume, distributed retention claims, hosted synchronization, a Linux read-only mount backend, lineage-aware statistics, fault injection, or Woundkeeping decay scheduling.

The Linux read-only execution-view backend is nevertheless an early post-baseline optimization target because it can make broad immutable trees cheap to share while mechanically enforcing narrow declared writable scopes.