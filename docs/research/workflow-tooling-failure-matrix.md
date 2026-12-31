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
| Purity discipline becomes more expensive than the work | Network/LLM/GPU workflow requires extensive purity scaffolding | Nix-style purity, sandboxing, explicit effects, conservative non-reuse | preserve useful identity/incrementality without requiring system-wide purity |
| Runtime graph mutation destroys inspectability | Produced data creates or rewrites nodes during execution | dynamic dependencies, dynamic task mapping, plan-time expansion | static authored graph with dynamic traversal; determine what elaboration belongs before execution |
| Partial fan-out interruption repeats completed work | 2,000 replicas stop after 1,173 complete | task-level persistence, output-based resume, checkpoints, scheduler replay | durable per-activation outcomes plus wake-list reconstruction |
| Crash during authoritative result record creates ambiguous completion | process dies after output bytes are written but before durable result/resolution record | atomic rename, transactions, two-phase transactional protocol, durable task records | exact record boundary between execution, validation, immutable-object durability, WakingResult record, and ActivationResolution |
| Retry duplicates side effects | flaky operation mutates external service then times out | idempotency keys, activity semantics, compensation, effect declaration | retry/effect contract that does not pretend arbitrary effects are safe |
| Retry consumes cyclic traversal budget | transient first attempt fails inside revise loop | retry policies, workflow replay, loop counters | retry remains activation-local and independent of revenance |
| Same inputs intentionally need a new stochastic result | sampler/agent revisited with identical declared inputs | cache bypass, random seeds, execution identity, activity retries | explicit execute-vs-substitute semantics |
| Prior failure should inform a new attempt without substituting for it | repair agent receives previous rejected patch | checkpoints/shared state, explicit artifacts, conversational state | separate substitution policy from prior-evidence availability |
| Valid negative result is confused with execution failure | evaluator returns `accepted=false` correctly | exit codes, typed results, state machines, branching outputs | execution failure / contract failure / declared outcome separation |
| Failed output may be garbage or valuable evidence | failed curl download vs rejected agent patch | log retention, failed work dirs, artifact stores, history databases | configurable failure evidence distinct from successful lineage and scratch |
| Very wide graph is rejected or operationally dangerous | 20,000 short replicas with only four executors | scheduler queues, map tasks, job arrays, dynamic expansion | graph cardinality separate from Servitor scheduling; hard concurrent admission is enforced by the execution machine/host, including for remote execution |
| Heterogeneous work is scheduled onto incompatible workers | GPU renderer and CPU compiler share graph | resource labels, worker pools, executors, queues, Kubernetes requests | capability/resource compatibility without making Servitor purpose semantic |
| Human approval holds expensive worker/process state | overnight approval after autonomous run | suspend nodes, durable workflow state, interrupts, signals | dedicated zero-command Vigil with no Servitor retained |
| Notification delivery becomes authoritative state | Slack/email delivery fails while gate exists | outbox/event log, alert managers, retries | Bell Tower separate from gate/event truth |
| Recurrence runs forever | agent/evaluator revise cycle never converges | loop bounds, retries, workflow cancellation, budgets | static cycle with explicit revenance/hard budget/stop policy |
| Sibling mutation leaks across branches | two agents edit same source checkout | sandbox copies, overlay FS, immutable inputs, branch workspaces | immutable shared parents and private mutable descendants |
| Workflow definition changes while work is suspended | graph is edited before interrupted run resumes | workflow versioning, deterministic replay constraints, deployment/version pinning | graph instance pinned to exact definition revision; continuation under new definition is explicit migration/fork |
| Historical metrics become incoherent after graph evolution | node renamed/split/merged and statistics are pooled by text name | source-control history, workflow version registries, semantic IDs, lineage metadata | permanent engine-authoritative definition history plus explicit Ritual/Summon/edge lineage across revisions |
| Definition history is deleted while execution observations remain | years of timing/traversal data outlive the workflow source that produced them | repository retention, provenance roots, metadata catalogs | retained observations root enough definition history to remain interpretable |
| Authored source and executed graph diverge | templates/configuration elaborate one source into different static graphs | compilation plans, generated DAG snapshots, deployment manifests | pin both authored definition revision and canonical elaborated graph identity |
| Deterministic replay assumptions do not fit agents | arbitrary LLM/tool action is replayed as if deterministic | event sourcing, workflow replay, activity separation | persist activation boundaries/history rather than requiring arbitrary action determinism |
| Randomized fault injection depends on scheduler order | same seed with `--jobs 4` vs `--jobs 8` faults different nodes | RNG streams, deterministic partitioning, keyed randomness | intervention assignment derived from stable semantic identity + campaign seed |
| Exact reuse silently erases an injected treatment | clean cached result satisfies fault-targeted activation | cache-key expansion, bypass policies, treatment identity | fault conditions/treatment identity participate in execution/reuse decision |
| Fault campaign contaminates organic failure corpus | synthetic failures mixed with natural failures | experiment labels, tags, provenance metadata | explicit injected-vs-organic origin in provenance and retained evidence |
| Subgraph abstraction hides global scheduling/caching | nested graph becomes opaque black box | child workflows, subDAGs, reusable modules, graph flattening | composition with globally visible scheduling, provenance, resource and reuse semantics |
| Child processes/resources survive nominal completion | shell exits while server/socket/GPU lease remains | process groups, cgroups, cleanup hooks, activity heartbeats | action completion includes recorded effects plus accounted-for residue |
| Shared mutable state creates hidden coupling | parallel actions mutate same checkout/database | immutable state, locking, transactions, explicit side effects | mutable execution state stays private; persistent filesystem state crosses through Capture/Publish, while Waking external authority is separately explicit and typed |
| Local reclamation accidentally propagates as remote deletion | laptop evicts archived payload, later sync causes archive loss | sparse/partial clones, promisor/remote-object semantics, replicated tombstones, lifecycle policies | physical absence must not synchronize as deletion; retention intent and residency stay distinct |
| Archive frees local bytes before remote durability is established | large experiment is evicted after one incomplete/unverified upload | checksums, durability acknowledgements, copy-count policy, transactional tiering | preservation-first Archive/Embalm; local Evict only after post-operation retention policy is proven satisfied |
| System cannot explain why work reran or was skipped | user sees surprising cache miss/hit | query/aquery/explain, provenance UI, task history | first-class `--why`/Mori's Index from authoritative plan and history |

This matrix should grow as concrete source investigation reveals additional failure modes.

## Required case-study format

Each studied system should be summarized only insofar as it illuminates matrix rows. A useful case-study record is:

```text
System:
Mechanism:
Failure mode addressed:
Concrete example:
Persisted state:
Assumptions:
Benefit:
Cost / complexity:
Known or plausible secondary failure mode:
Why it fits or does not fit GIWRI:
Candidate GIWRI decision: adopt | adapt | reject | unresolved
Primary sources:
```

The study should avoid generic statements such as "Temporal is durable" or "Nix is reproducible." It should identify the mechanism and the boundary where that claim stops being true.

## Initial mechanism hypotheses to test

These are working hypotheses from design discussion, not final conclusions about the external systems.

### Declared dependency identity from build systems

Likely useful:

- explicit/canonical action identity;
- content-addressed immutable state;
- incremental replanning;
- explanation of invalidation/reuse decisions;
- private execution/sandbox concepts.

Likely adaptation:

- GIWRI should use conservative reuse contracts instead of demanding full hermeticity for arbitrary agentic shell work.

### Immutable identity from Nix without universal purity

Likely useful:

- immutable state and identity;
- reproducible references;
- separation between logical identity and mutable host reality.

Likely rejection/adaptation:

- do not organize an inherently nondeterministic agentic system around making every action pure before it is usable.

### Partial task durability from scientific workflows

Likely useful:

- successful independent work survives interruption;
- large fan-outs are ordinary workloads;
- resume is selective rather than whole-workflow restart;
- artifact/dataflow identity matters.

GIWRI question:

- can partial resume emerge directly from recorded activation identity and replanning rather than a special mode tied to filesystem outputs?

### Durable waiting/retry mechanisms from orchestration systems

Likely useful:

- durable control state;
- retry metadata;
- crash recovery;
- explicit waiting/suspension.

GIWRI adaptation:

- arbitrary action code should not need deterministic workflow replay;
- human waiting should initially be a dedicated Vigil rather than suspended arbitrary agent processes.

### Agent checkpoints without giant shared mutable state

Likely useful:

- retained prior context/evidence;
- bounded loops;
- interruption/resume;
- human intervention.

GIWRI adaptation:

- evidence should normally be explicit immutable/provenance-linked state rather than one mutable workflow-state object shared across graph participants.

### Git-like definition history without treating source text as enough

Likely useful:

- immutable snapshots;
- parent revision history;
- branching and comparison;
- stable external origins such as Git revisions.

GIWRI adaptation:

- definition history must additionally pin the canonical elaborated graph and preserve semantic graph-entity lineage across rename/split/merge/replacement events;
- workflow-definition history remains engine-authoritative and outside workflow CAS/reclamation authority;
- exact revision identity and longitudinal identity are separate questions.

See [`workflow-definition-lineage.md`](../workflow-definition-lineage.md).

## Reference workflows for mechanism comparison

Every major design decision should eventually be exercised through a small reference Ritual or equivalent test fixture.

1. **Deterministic diamond** — one upstream change invalidates exactly the necessary descendants.
2. **Undeclared-input trap** — action appears deterministic but reads undeclared environment.
3. **Stochastic replicate fan-out** — many identical experimental inputs intentionally execute independently.
4. **Partial wide-run resume** — stop after a known subset is recorded, then resume without repeating resolved work.
5. **Retry + revenance** — two retries per activation inside a graph that can revisit the same Summon three times.
6. **Exact reuse on revenance** — revisit deterministic Summon with unchanged effective input and resolve without a Waking.
7. **Prior-failure evidence** — new stochastic attempt consumes a rejected predecessor as evidence but does not substitute it.
8. **Structured negative result** — action executes correctly and returns a workflow-defined negative outcome.
9. **Failure retention contrast** — worthless partial download discarded; rich rejected candidate retained.
10. **Explicit external effect** — flaky side-effecting operation demonstrates retry/idempotency constraints.
11. **Vigil** — workflow waits overnight without retaining an executor.
12. **Bell Tower failure** — notification delivery fails while authoritative Vigil remains pending.
13. **Crash during result record** — immutable bytes may exist but interrupted work cannot appear as a recorded successful ActivationResolution.
14. **Private sibling edits** — sibling descendants cannot observe one another's mutable writes.
15. **Static large fan-out** — 20,000 short activations schedule correctly on a small executor pool.
16. **Definition drift** — a suspended graph instance remains pinned when the source workflow is edited.
17. **Definition lineage** — rename a Summon, split another into two, and preserve/query explicit longitudinal correspondence without pooling incompatible revisions.
18. **Authored vs elaborated identity** — one authored definition elaborates to different static graphs under fixed configuration, and every execution pins the exact elaborated graph.
19. **Retained observation roots definition history** — historical execution statistics remain explainable after external source control disappears.
20. **Seeded fault campaign** — changing scheduler concurrency does not change intervention assignment.
21. **Fault-vs-cache** — cached clean success cannot erase a treatment requiring faulted execution.
22. **Subgraph reuse** — same component instantiated twice remains visible to global scheduler/provenance.
23. **Residue leak** — child process survives command exit and completion is not falsely declared quiescent.
24. **Archive-before-evict** — remote/provider failure or insufficient copy count cannot cause local payload loss during Embalm.
25. **Sparse replica sync** — payload absent on one authority replica remains resident on another after history synchronization.

These reference cases can later become conformance tests, examples, simulator fixtures, and empirical benchmark graphs.

## Decision record output

The finished investigation should not end as an annotated bibliography. For every high-impact matrix row it should produce a compact decision record:

```text
Failure mode:
Reference Ritual:
Mechanisms observed:
Trade-offs:
GIWRI decision: adopt | adapt | reject
Reason:
Required invariant:
Required provenance / --why behavior:
Open implementation choices:
```

Those records should then drive the technical specification and implementation roadmap.

The intended final artifact is:

> **GIWRI design landscape: mechanisms adopted, adapted, rejected, and why.**

Ritual syntax should encode those decisions only after they are understood.
