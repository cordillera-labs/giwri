# Workflow tooling failure matrix

GIWRI should not choose workflow semantics by copying whichever existing system looks most similar. Existing workflow, build, scientific-computing, durable-execution, and agent-graph systems each encode a different set of scars: failure modes they were built to avoid, trade-offs they accepted, and classes of workload they privilege.

This investigation asks a narrower engineering question:

> **For each failure mode relevant to experimental agentic graph engineering, what mechanisms do existing systems use, what do those mechanisms cost, and which trade-offs should GIWRI adopt, adapt, or reject?**

The goal is not to produce a framework feature-comparison table. It is to produce a **failure-mode matrix** that informs GIWRI's semantic choices before the Ritual authoring format is stabilized.

This study is complementary to the broader literature reviews in [`empirical-graph-literature-review-agenda.md`](empirical-graph-literature-review-agenda.md). The literature reviews ask what mature research fields know about graph/process behavior. This study asks what concrete workflow tools have learned from operating real systems.

## Research posture

The unit of comparison is a **failure mode**, not a product.

For each failure mode, the study should answer:

1. What concrete workflow exposes the problem?
2. Which existing systems encounter it?
3. What mechanism does each system use?
4. What assumptions does that mechanism rely on?
5. What user-visible complexity does it impose?
6. What correctness, performance, or operability does it buy?
7. What new failure modes does it create?
8. What state must be persisted for recovery and explanation?
9. Can the system explain afterward why work did or did not run?
10. Does the mechanism remain appropriate for nondeterministic agentic work?
11. Should GIWRI **adopt**, **adapt**, or **reject** the mechanism?
12. What invariant or reference Ritual should verify the GIWRI decision?

The resulting work should prefer current primary sources: official technical documentation, architecture documentation, source code where necessary, and primary papers. Secondary commentary may help identify failure modes but should not be the basis for semantic claims.

## Systems to investigate

The initial comparison set should deliberately span several traditions rather than search for one nearest neighbor.

### Incremental and build systems

- Bazel
- Buck2
- Shake
- Nix

Primary questions: dependency declaration/discovery, action identity, sandboxing, hermeticity, cache correctness, invalidation, incremental execution, remote/local state, explanation of rebuilds, and the operational cost of purity.

### Scientific and data workflow systems

- Snakemake
- Nextflow
- Common Workflow Language implementations where relevant
- WDL/Cromwell where relevant

Primary questions: large fan-out, partial completion, resume, scientific reproducibility, file/artifact identity, retry handling, cluster scheduling, dynamic expansion, provenance, and long-running experiments.

### Durable workflow/orchestration systems

- Temporal
- Prefect
- Airflow
- Argo Workflows

Primary questions: durable state, retries, crash recovery, checkpoints, dynamic task expansion, scheduling, idempotency, side effects, human waiting, workflow-definition drift, and operational visibility.

### Agent graph systems

- LangGraph
- other contemporary agent-graph systems only where they expose materially distinct mechanisms

Primary questions: recurrence, checkpoints, shared state, interrupts, human-in-the-loop behavior, agent retries, subgraphs, state persistence, and what is or is not reconstructible from execution history.

Additional systems should be added only when they illuminate a failure mode not well represented above.

## Failure-mode matrix

The matrix below is the investigation skeleton. Rows are questions to resolve, not claims about current tools.

| Failure mode | Reference problem | Mechanisms to compare | GIWRI decision target |
|---|---|---|---|
| Undeclared environmental input invalidates reuse | Deterministic action reads undeclared file/env/network state | hermetic sandboxes, tracing, declared inputs, conservative cache policy | how GIWRI bounds exact reuse without pretending arbitrary shell actions are pure |
| Purity requirements become unusable | Network/LLM/GPU action cannot be made hermetic cheaply | purity models, explicit impurity/effects, never-cache defaults | practical uncertainty model rather than system-wide purity |
| Runtime graph mutation destroys inspectability | Produced data creates new nodes/edges during execution | dynamic DAG/task generation, deferred planning, static expansion | preserve static authored topology while allowing plan-time elaboration |
| Interrupted wide fan-out repeats completed work | 2,000 replicas interrupted after 1,173 complete | task-instance persistence, cache reuse, checkpoint/resume | activation-level committed outcomes and wake-list reconstruction |
| Crash during publication leaves ambiguous success | Process dies after producing output but before metadata commit | atomic rename, transactional metadata, checkpoints | explicit transactional publication boundary |
| Retry duplicates a side effect | flaky external API write or mutable database operation | idempotency keys, effect declarations, retry controls | retry/effect contract and explicit unsafe cases |
| Retry budget is confused with control recurrence | flaky action inside evaluator/reviser loop | retry counters vs workflow-loop counters | retry repeats attempt; revenance repeats semantic visit |
| Same inputs intentionally require a new sample | stochastic agent or optimizer revisited with identical inputs | cache bypass, nonce/run identity, explicit nondeterminism | always-execute semantics independent of input equality |
| Previous failed result should inform but not substitute | repair agent sees prior rejected attempt | checkpoint state, shared memory, explicit prior artifacts | prior-evidence exposure independent of substitution policy |
| Process success is not workflow success | evaluator returns valid rejection | exit codes, typed results, trigger rules, result schemas | distinguish execution failure, contract failure, and valid declared outcome |
| Failed outputs range from garbage to valuable evidence | failed curl vs rejected agent attempt | logs, retained failed artifacts, retry history | configurable failure-evidence retention/Ash Drawer |
| Large authored fan-out is mistaken for excessive concurrency | 20,000 short replicas, 4 workers | scheduler queues, concurrency pools, DAG expansion limits | no semantic fan-out cap; resources constrain execution |
| Heterogeneous resources create queue/path effects | GPU node, CPU node, network-bound node | resource requests, pools, labels, executors | Servitor compatibility + explicit resource ceilings |
| Human pause holds expensive execution resources | overnight approval after autonomous analysis | workflow suspension, interrupts, external signals | dedicated zero-command Vigil with no worker retained |
| Notification failure corrupts workflow state | attention delivery unavailable while gate is pending | event/outbox patterns, callbacks, polling | Bell Tower delivery non-authoritative and distinct from Vigil state |
| Recurrence can run forever | revise/evaluate loop never converges | iteration caps, timeouts, budgets, workflow cancellation | bounded revenance + hard budgets + stop predicates |
| Sibling mutable work contaminates another branch | two agents edit same project state | workspaces, sandboxes, copies, snapshots | immutable parent + private mutable descendants |
| Workflow can erase useful historical evidence | failing agent deletes previous attempts | permissions, immutable stores, admin separation | workflow cannot reclaim authoritative history |
| Workflow-definition drift makes resume ambiguous | Ritual changes between interrupted runs | versioning, code snapshots, workflow replay rules | graph-definition identity and explicit resume compatibility |
| Deterministic replay is incompatible with arbitrary nondeterministic nodes | agent/API output cannot be replayed from code alone | event sourcing, deterministic workflow code, checkpoints | persist activation boundaries/results rather than require arbitrary action replay |
| Cache identity accidentally includes scheduler order | concurrency changes which stochastic/fault events occur | deterministic IDs/seeds, centralized RNG, scheduling constraints | stable identity-derived randomness independent of Servitor order |
| Injected faults disappear behind a clean cache hit | fault campaign targets exactly reusable node | cache invalidation, fault overlays, forced execution | campaign treatment participates in effective execution conditions |
| Synthetic and organic failures become indistinguishable | injected timeout enters negative-data corpus | fault metadata, separate outcome classes | injected origin recorded explicitly in provenance |
| Subgraphs hide scheduling or provenance | reusable component invoked twice concurrently | nested DAGs, child workflows, task groups | composition without opaque scheduler/provenance boundaries |
| Cancellation leaves children/resources unquiet | parent process dies with child processes or leases | process groups, cleanup hooks, heartbeats, leases | activation residue/quiescence accounting |
| Dynamic shared state creates races and irreproducibility | two agents update common scratch/state object | shared stores, transactional state, channels, locks | shared mutable state must be explicit effect |
| Reuse after code/config change is too broad or too narrow | implementation or environment changed | content hashes, action keys, dependency fingerprints | semantic definition digest and observable runtime contract |
| Partial retry/resume loses history of consumed budgets | crash after retry 1, before retry 2 | persisted attempt state, durable counters | retries/revenance are historical facts reconstructed exactly |
| Rare recovery paths are untested | fallback exists but never naturally triggered | chaos testing, fault injection, test fixtures | reproducible fault campaigns exercising control edges |
| Workflow cannot explain why an action ran | user sees unexpected recomputation | rebuild explanations, event histories, cache-debug tools | typed provenance and `--why` as first-class capability |
| Workflow cannot explain why an action did not run | exact reuse or branch pruning hides reasoning | planner diagnostics, cache-hit metadata | record resolution reason including reuse/branch decisions |
| Resume after mixed success/failure conflates unresolved with failed | some replicas succeeded, some rejected, some crashed, some never ran | per-task states, DAG-run states, checkpoints | explicit committed outcome vs unresolved activation |
| External services change underneath a supposedly identical graph | LLM/API/model version drift | environment pinning, version capture, explicit nondeterminism | record observed environment/model identity where available without claiming exhaustive state |
| Large history becomes operationally expensive | years of activation evidence | retention policies, archival tiers, garbage collection | workflow-declared disposability but admin-only historical reclamation |

The matrix should grow only when a newly observed failure mode changes a GIWRI design decision or reference test.

## Reference workflows

The same small reference workflows should be expressed conceptually against each system where practical. This avoids vague statements such as "system X supports retries" when the real behavior depends on how retries interact with state, caching, or side effects.

### 1. Deterministic diamond

```text
      B
     / \
A --    -- D
     \ /
      C
```

Change one declared input and determine exactly what reruns, what can be reused, and how the system explains the decision.

Tests:

- exact incremental reuse;
- undeclared-input behavior;
- action identity;
- clean versus incremental equivalence;
- `why`/explanation quality.

### 2. Wide stochastic fan-out

```text
seed/input
   -> 2,000 independent stochastic activations
   -> gather
```

Interrupt after partial completion and resume.

Tests:

- per-activation durability;
- large ready queues;
- scheduler/resource behavior;
- partial success;
- unfinished versus failed distinction;
- whether completed stochastic samples are accidentally rerun.

### 3. Flaky action inside a cycle

```text
propose -> evaluate -> revise
   ^                    |
   |____________________|
```

The propose/revise action also suffers transient transport failure.

Tests:

- retries versus semantic recurrence;
- persisted retry budget;
- recurrence budget;
- failure routing;
- whether retry history contaminates control-loop counts.

### 4. Exact reuse on revenance

A deterministic node is revisited through a control cycle with identical effective inputs.

Tests:

- new semantic visit exists;
- exact prior success may resolve it;
- no physical execution is required;
- provenance can explain revenance without Waking.

### 5. Stochastic revenance

A stochastic node is revisited with identical declared task inputs because a downstream evaluator rejected the first attempt.

Tests:

- forced execution despite input equality;
- independent sample identity;
- optional previous-failure evidence;
- quality/cost impact of repeated attempts.

### 6. Structured negative outcome

A process exits normally and emits a valid result indicating rejection.

Tests:

- negative outcome is not misclassified as infrastructure failure;
- control edges can branch on outcome;
- retries do not happen accidentally;
- evidence retention is configurable.

### 7. Side-effecting retry

An action makes an external mutable change and then times out before confirming success.

Tests:

- idempotency model;
- declared effect handling;
- retry safety;
- provenance of uncertain external state.

### 8. Dedicated human gate

Autonomous work completes, then waits overnight for human choice between two control edges.

Tests:

- no worker/process remains alive;
- durable pending state;
- notification delivery can fail independently;
- resume after process restart;
- human input becomes provenance.

### 9. Private sibling edits

Two independent actions modify the same immutable base project.

Tests:

- isolated descendants;
- no write leakage;
- independent commit/publication;
- later explicit merge/gather behavior.

### 10. Fault campaign

Run the same graph as a control cohort and as a seeded treatment cohort that injects first-attempt failures in a subset of activations.

Tests:

- treatment selection stable under different `--jobs` values;
- synthetic failures distinguished from organic failures;
- retry recovery measured correctly;
- exact reuse does not erase treatment;
- campaign provenance supports exact cohort reconstruction.

### 11. Definition drift across resume

Interrupt a graph, modify its definition, then request resume.

Tests:

- whether the system resumes, rejects, forks, or migrates history;
- what identity is used for the old and new graph;
- whether reused results remain explainable.

### 12. Crash during publication

Terminate execution between process completion, output validation, CAS publication, and provenance commit.

Tests:

- no ambiguous partial success;
- restart recovery;
- orphan cleanup;
- atomicity boundary.

## Per-system investigation template

Each system should get a short technical profile organized around the matrix rather than a generic product overview.

```text
System:
Primary workload tradition:
Execution/state model:
Graph-definition model:
Persistence model:
Reuse/cache identity:
Retry model:
Dynamic graph behavior:
Partial-resume behavior:
Human-wait behavior:
Side-effect model:
Failure/result classification:
Provenance/explanation model:
Fault-testing support:
Important constraints:
Known pain points/scars:
GIWRI mechanisms worth adopting:
GIWRI mechanisms worth adapting:
GIWRI mechanisms worth rejecting:
Open questions requiring an executable experiment:
```

Where documentation is ambiguous, the study should build the smallest executable fixture needed to answer the question instead of inferring behavior from marketing language.

## Adopt / adapt / reject discipline

The investigation is useful only if it produces decisions.

### Adopt

Use when an existing mechanism maps cleanly onto GIWRI's workload and design laws.

Example form:

> **Adopt:** transactional immutable output publication because interruption must not produce ambiguous success.

### Adapt

Use when the underlying mechanism is valuable but the source system's assumptions do not fit nondeterministic experimental graphs.

Example form:

> **Adapt:** build-system action identity and exact reuse, but only for actions that declare a sufficiently strong reuse contract; arbitrary shell/agent actions remain conservative.

### Reject

Use when a mechanism solves a source-system problem by imposing a cost or semantic assumption GIWRI should not inherit.

Example form:

> **Reject:** system-wide purity as the organizing principle. GIWRI's target workloads include network services, agents, stochastic optimizers, hardware variation, and explicit effects; uncertainty should be modeled rather than denied.

A rejection should always state what problem the rejected mechanism was solving and what GIWRI uses instead.

## Expected final deliverable

The completed study should produce a document titled conceptually:

> **GIWRI design landscape: mechanisms adopted, adapted, rejected, and why**

It should be organized by mechanism/failure mode, not by vendor or framework.

A mature section should look like:

```text
Failure mode: interrupted wide experiment repeats completed work

Evidence:
- System A persists task-instance outcomes ...
- System B relies primarily on cache/output existence ...
- System C checkpoints workflow state ...

Trade-offs:
- ...

GIWRI decision:
- activation completion is durable;
- successful and resolved-negative outcomes remain resolved;
- unresolved activations alone return to the wake list;
- resume is replanning over committed history, not replaying scheduler position.

Required invariant/reference Ritual:
- interrupt a 2,000-activation fan-out at arbitrary points and verify only unresolved activations require work after restart.
```

The final result should directly inform the canonical semantic model and only then the Ritual syntax.

## Questions that must be resolved before stabilizing Ritual syntax

At minimum, the workflow-tooling investigation should give GIWRI evidence for decisions on:

- graph elaboration versus runtime mutation;
- activation/attempt identity;
- exact reuse identity and conservative nondeterminism;
- prior-evidence exposure;
- structured outcome classification;
- retry/effect safety;
- partial fan-out resume;
- graph-definition drift across resume;
- transactional publication;
- resource scheduling and large fan-out;
- human gates and attention separation;
- subgraph composition visibility;
- fault-campaign interaction with caching and provenance;
- scheduler-independent randomized treatment assignment;
- historical evidence retention and reclamation boundaries;
- causal explanation of why work ran, reused, failed, branched, or remained unresolved.

The authoring format should express the selected semantics. It should not be allowed to decide them accidentally.
