# GIWRI Architecture Snapshot

> **Nothing is dead. It is merely cached incorrectly.**
>
> — Skivrik Gravegrin, Senior Dependency Necromancer

This is the repository-local implementation companion to the canonical GIWRI Draft 0.9 technical specification. It records the boundaries that matter before code exists. The complete technical specification is maintained separately until it can be copied into this repository byte-for-byte.

## Product definition

GIWRI is a **Rust-first, local-first declarative graph engine for agentic loop engineering**.

Its shortest definition is:

> **Build-system-style incrementality underneath an agent workflow control graph.**

The generic substrate is intentionally mundane: shell commands connected by a declared engineering graph. Agents, compilers, tests, Blender renders, simulations, HTTP clients, evaluators, optimizers, and ordinary scripts are graph participants rather than privileged orchestration categories.

GIWRI is deliberately **semantically opaque to node purpose**. Terms such as candidate, evaluator, scorer, worker, reviewer, or winner belong to workflow authors and higher-level systems, not the GIWRI execution ontology.

GIWRI governs declared inputs, outputs, filesystem bindings, resources, capabilities, effects, reuse, scheduling, gates, attention, and provenance.

## Boring execution kernel, rich immutable evidence

> **Boring execution kernel, rich immutable evidence.**

This is a top-level architecture law.

The execution kernel should remain deliberately narrow. It is responsible for planning and traversing the declared graph, materializing execution state, assigning work to compatible workers, enforcing execution/control semantics, publishing committed outcomes, and recording authoritative facts about what occurred.

It should **not** contain the analytical meaning later derived from those facts.

The kernel records facts. Higher layers interpret them.

That means the kernel may record detailed immutable or append-only evidence such as:

- exact workflow-definition revision and canonical elaborated graph identity;
- normalized effective non-secret configuration and execution/treatment configuration;
- graph-instance, Summon, activation, Waking, retry, and revenance identities;
- ready, queue, start, finish, publication, and resolution timestamps;
- retry, reuse, control-edge, and terminal-state decisions;
- execution failure, contract failure, and declared-result classes;
- committed artifact and retained-failure-evidence references;
- declared runtime/resource contracts and observed resource use where practical;
- fault/intervention provenance and other execution overlays;
- enough engine/runtime identity to explain observations without pretending the declared state exhausts reality.

The kernel should not own derived concepts such as path entropy, p90 latency, retry marginal value, edge importance, graph quality, workflow recommendations, counterfactual predictions, simulator models, or longitudinal research conclusions. Those belong to downstream analytics and research tooling and should be recomputable from retained evidence.

> **Preserve observations; recompute interpretations.**

Facts should flow outward from authoritative execution and definition history into analytics, simulation, visualization, and policy research. Analytical authority must not silently flow backward into historical execution.

A later system may use historical evidence to propose a new Ritual revision, retry policy, evaluator placement, recovery path, or other graph change. That proposal becomes a new explicit definition revision and, when executed, a new experiment. The scheduler does not silently mutate the graph because an analytical layer decided a prior choice looked inefficient.

This separation is the primary defense against integration coupling as GIWRI grows into richer graph measurement, longitudinal analysis, fault campaigns, workflow-definition lineage, and simulation tooling.

Detailed evidence does not mean indiscriminate environment capture. Secrets and credentials must be referenced, redacted, or omitted rather than immortalized in provenance, and incidental host state should only be recorded where it is declared, observable, and useful to execution explanation or later analysis.

## Workflow authoring is history-aware; execution is revision-pinned

Workflow authoring and workflow execution are separate responsibilities.

For a tracked Ritual, GIWRI's authoritative workflow-definition history should record immutable revisions and longitudinal entity correspondence. The human-readable workflow file remains important, but it should be treated as a **working projection of tracked definition state**, not as the only authority for historical meaning.

The intended editing path is therefore through GIWRI's workflow-authoring commands. Those commands may add, remove, rename, split, merge, reconnect, or otherwise modify graph structures while recording lineage intent at the same time. The exact CLI vocabulary is not frozen.

A later GUI editor should call the same structured authoring/history operations rather than maintaining a parallel model.

Raw text editing remains supported. If the parsed/normalized working definition differs from the registered tracked revision, GIWRI should report **unregistered workflow changes** and offer reconciliation rather than guessing ancestry from names or textual similarity. Reconciliation may ask whether a newly observed Summon is new, a rename/continuation, a split, a replacement, or intentionally unrelated to existing entities.

Automatic similarity heuristics may suggest likely lineage relationships, but ambiguous correspondence must not silently become authoritative history.

If execution proceeds before those relationships are reconciled, GIWRI still creates or preserves an exact immutable definition revision. Its lineage is **unbound**: the graph that ran is known exactly, while some longitudinal correspondence remains unresolved.

A complete Ritual arriving with no verifiable prior lineage may be reported as **apocryphal** without implying invalidity or unsafe code. It may execute, become a new lineage root, or later be attached to recovered provenance. Copy/paste is not inherently apocryphal: exact content identity may recover a known published or exported origin regardless of transport.

> **Execution may proceed with unbound lineage. It should not proceed without preserving the definition.**

> **Capture lineage intent when the workflow changes, not months later when analysis needs it.**

The execution kernel does not need to understand authoring operations or lineage reconciliation. It consumes a pinned normalized definition revision and records what happens. Bound, unbound, and apocryphal status belong to the authoring/definition-history layer; they do not change the kernel's requirement to pin and preserve the exact definition that executed.

See [`workflow-definition-lineage.md`](workflow-definition-lineage.md) for the detailed model.

## Core state law

> **Immutable state is shared. Mutable state is private. Shared mutable state is an explicit effect.**

A source tree or prior workflow state normally enters execution as immutable content-addressed state. An action that edits existing state receives a private descendant. Sibling actions may edit the same parent concurrently without sharing writes. Mutable host state such as a live checkout, database, device, or external service is an explicit effect.

The filesystem binding algebra is:

| Binding | Meaning |
|---|---|
| `read` | Immutable existing input |
| `edit` | Private mutable descendant of immutable input |
| `output` | Newly created durable artifact |
| `scratch` | Private disposable activation state |
| `effect` | Explicitly shared mutable external reality |

## Workflow integrity and engine-private state

GIWRI does not claim to sandbox hostile arbitrary code. It does, however, have an important workflow-integrity threat model: strongly objective-driven nodes may discover that corrupting parallel state, deleting history, modifying judgment inputs, or monopolizing resources improves an apparent objective.

Therefore:

> **Engine-authoritative state is outside the delegable workflow capability space.**

Physical CAS objects, authoritative provenance/admin metadata, retention roots, reclamation controls, and equivalent engine internals are not workflow paths. A workflow binding that attempts to address one is a validation error, not an escalation opportunity.

Workflow processes receive artifacts materialized into activation-local execution views. They do not receive the Stash Vault keys.

A direct symlink from a workflow-visible path into the authoritative CAS is not an acceptable execution-view backend.

## Planning, execution, and reclamation

These authorities remain deliberately separate:

> **Planning decides what should happen. Execution changes workflow state. Reclamation decides what may cease to be retained. None inherits the authority of the others.**

Invalidation may declare state unusable; it must not itself mutate the state being invalidated.

Scratch cleanup is part of activation execution semantics. Durable-history deletion is not.

> **A workflow may declare disposability; it may not perform historical reclamation.**

Reclamation occurs only through dedicated engine/administrative commands and APIs. Retention-root mutation and physical unreachable-object collection are distinct operations.

## Storage model

Logical semantic content identity is separate from physical storage representation:

- `ContentDigest` identifies semantic bytes/state used by graph and reuse semantics.
- `StorageObjectId` identifies immutable physical representations.
- directory/project states use Merkle-style trees;
- unchanged files and subtrees are shared among descendants;
- large-object representation may later move from whole blobs to chunk manifests without changing logical identity.

The storage corollary is:

> **Logical histories may branch explosively; physical storage should grow mostly with novel content.**

And, in Stash terminology:

> **“Seven hundred references to the femur remain. There is still only one femur.”**
>
> — Stash reconciliation report

## Generic action contract

The eventual shell-action contract is:

> `command + declared semantic inputs + runtime/capability contract + output/result contract + reuse policy = GIWRI action`

GIWRI hashes what the workflow can name and records what it can observe. It does not claim the declared state exhausts reality.

Reuse policy distinguishes exact substitution, evidence reuse, and never-reuse execution. Arbitrary shell actions should begin conservatively with `reuse = never` unless a stronger contract is deliberately declared.

## Dependency and control graphs

GIWRI separates three concepts:

1. **Artifact dependency graph** — acyclic causal dependencies. Cycles are invalid chant circles.
2. **Workflow control graph** — later may contain deliberate bounded recurrence.
3. **Realized activation/provenance graph** — historical and always acyclic because each visit is a distinct activation.

A retry is another attempt at one activation. A **revenance** is a new semantic visit.

The operational distinction is important:

> **Retries execute again. Revenances revisit.**

A retry is another physical Waking of the same unresolved Activation and therefore cannot be satisfied by exact substitution. A revenance creates a new Activation when bounded control returns to a Summon; that new Activation undergoes ordinary reuse planning and may resolve from a compatible committed result without any new Waking.

Graph definitions are intended eventually to be reusable components whose internals remain visible to the global scheduler, cache, provenance, and gate machinery.

## Fault injection execution boundary

Fault campaigns are execution overlays rather than mutations of the ordinary functional Ritual definition. The first fault-engine version, planned after the minimal V1 release boundary, is intentionally narrow: **injected faults target physical Wakings**.

Reuse planning therefore precedes Waking-scoped intervention assignment. If a new Activation resolves through exact substitution, no Waking exists and no Waking-level fault decision is evaluated. A retry necessarily creates another Waking and receives another retry-coordinate intervention decision. A revenance creates a new Activation and receives a new revenance-coordinate intervention decision only if that Activation actually requires physical execution.

Deterministic fault assignment must be based on the complete effective execution envelope presented to the sandbox before the fault is applied: command and arguments, semantic inputs, filesystem bindings and visibility scopes, mapped bindings, output/result definitions, capabilities, network/effect permissions, relevant resources/runtime contracts, and any other declared value that changes what the Waking can observe, access, execute, or produce.

Historical identity and descriptive metadata do not belong in that locus merely because they identify the observation. `GraphInstanceId`, historical Activation/Waking UUIDs, scheduler order, Servitor identity, timestamps, run titles, tags, study/control/treatment labels, mnemonics, and unrelated graph structure must not perturb an otherwise unchanged fault assignment.

Retry and revenance coordinates **do** participate because they are semantic coordinates of deliberately repeated execution. Randomness must be addressable from stable semantic coordinates rather than consumed from a global PRNG stream or graph-order counter, so changing concurrency or unrelated graph structure cannot shift decisions elsewhere.

The seed, derivation/PRNG algorithm version, policy revision, effective execution-envelope fingerprint, retry/revenance coordinates, and realized intervention must be preserved as typed provenance. Injected outcomes must remain distinguishable from organic failures.

The complete normative requirements and conformance fixtures are in [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md).

## Authority and escalation

Authority narrows through delegation. A nested component may receive a subset of its caller's permitted envelope; it may not silently widen it.

Future escalation is a generic request mechanism, not an agent-specific semantic:

> **The dead may petition the living. They may not license themselves.**

A node may be allowed to request additional judgment, budget, or a delegable capability. Making the request grants nothing. Engine-reserved authority is not grantable even through escalation.

## Human gates and attention

A future **Manual Gate** durably suspends workflow progress until structured human input arrives. In lore, the suspended state is a **Vigil**. No worker process should remain alive merely because human judgment is pending.

The **Bell Tower** is a separate future attention system:

- event log: what happened;
- Bell Tower: what deserves attention;
- Vigil/escalation: what human decision or authority is required.

Delivery mechanisms must remain pluggable and non-authoritative.

> **The Bell Tower may fail to ring. It may not change what happened.**

A later daemon may deliver attention events or service waiting/scheduled work, but the daemon is not a V1 requirement and must not become the semantic source of truth.

## Post-execution residue and crashes

A future lifecycle hardening rule is:

> **An action is not finished until its declared effects are committed and its residue is either gone or accounted for.**

Process exit is not necessarily action completion. Child processes, sockets, mounts, leases, devices, temporary services, and other activation-owned resources may need quiescence accounting.

Crash evidence must never masquerade as successful state. Core dumps are disabled by default because they are large and sensitive; later policies may opt into metadata, minidump, or core capture.

## V1 boundary

Minimal V1 is the end of Milestone 3 in [`roadmap.md`](roadmap.md). It proves:

- static artifact graph and stable identity;
- generic shell actions;
- `read/edit/output/scratch/effect` semantics;
- private execution views;
- local immutable CAS/Merkle state;
- ungrantable engine-private namespaces;
- transactional output publication;
- exact reuse for controlled contracts;
- deterministic provenance/events and `--why`;
- basic resource ceilings;
- conservative dedicated reclamation.

It does **not** require cyclic control, graph composition, human gates, escalation, Bell Tower delivery, a daemon, rich residue enforcement, core dumps, content-defined chunking, remote CAS, lineage-aware statistics, fault injection, or Woundkeeping decay scheduling.
