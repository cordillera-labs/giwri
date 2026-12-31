# Empirical agentic graph engineering

GIWRI is intended to do more than execute agentic workflows. It is intended to make the **graph itself a measurable and experimentally tractable engineering object**.

The core research framing is:

> **GIWRI is an execution engine in which the workflow itself can be treated as an experimental system.**

A declarative agentic graph is not merely an implementation of a process. It is a collection of engineering hypotheses about how work should be organized: which dependencies matter, where evaluation belongs, how much retry and recurrence are worthwhile, how much parallel sampling is useful, which recovery paths deserve to exist, which failures should be retained as evidence, and which expensive operations actually improve outcomes.

GIWRI aims to make those hypotheses measurable.

## Why this matters

Agentic engineering is rapidly moving from single interactive assistants toward graphs and loops of autonomous workers, evaluators, tools, renderers, compilers, optimizers, and other processes. Many of the architectural choices in those graphs are currently made by convention, intuition, or copied examples.

A workflow may have three retries because three is a familiar number. An evaluator may run after every generation because that topology is easy to draw. A reviser loop may permit five cycles because five feels bounded. A fan-out may use twenty candidates because that worked once. A fallback branch may remain forever because nobody knows whether it still contributes.

Those are empirical questions masquerading as configuration.

GIWRI should make it possible to ask, using real execution evidence:

- How long does this Ritual actually take: mean, median, p90, p95, and p99?
- Which Summons dominate wall-clock time, queue time, compute cost, token cost, or storage growth?
- Which nodes and edges are commonly traversed, rarely traversed, or never traversed?
- What is the distribution of realized path lengths through the static graph?
- How often are recurrence budgets used, and how often are they exhausted?
- How much completion probability does each retry actually recover?
- Which failure classes benefit from retries, and which simply repeat deterministic failure?
- How much does additional stochastic fan-out improve downstream acceptance or quality?
- Which recovery branches matter only under rare failures?
- Which branches consume complexity without measurable benefit?
- Does exposing previous failed attempts as evidence improve later agent performance, reduce diversity, or both?
- Does moving, removing, duplicating, or changing an evaluator improve the quality/cost/latency trade-off?
- Which graph motifs work well for which classes of problems?

The goal is not one universal optimal graph. The goal is an evidence base for **how agentic graph architectures behave under different workloads and constraints**.

## Static graph, dynamic traversal

A central requirement for this research framing is that a Ritual defines the declared executable templates and permitted connectivity before execution begins, while declared expansion sites may instantiate finite mapped activations from recorded runtime collections.

Artifact dependencies remain acyclic. The later workflow-control graph may contain deliberate bounded cycles. Runtime execution may traverse declared control and instantiate mapped activations only at declared expansion sites; it may not invent undeclared executable definitions or connectivity.

This makes the authored graph a stable experimental object while allowing realized execution and mapped multiplicity to vary from run to run.

A single graph definition can therefore produce many realized histories:

```text
static/declarative Ritual
    -> realized path A
    -> realized path B
    -> realized mapped expansion C
    -> ...
```

The legal executable structure is known. Realized path, expansion membership, recurrence count, retry count, outcomes, resource use, and timing are observed.

## The execution record is experimental evidence

GIWRI's execution semantics are useful to this research program because they create durable boundaries around individual observations.

A Servitor picks up a Waking, executes it inside private state, and either records a durable terminal result/evidence record or does not. Eligible immutable outputs are stored and become authoritative only through Record and an `ActivationResolution`; failed attempts can retain configurable evidence separately from successful artifact lineage. Interrupted work that never records remains unresolved rather than becoming ambiguous partial success.

`Publish` is reserved for the separate operation that applies selected immutable state to an external mutable filesystem. It is not the verb for recording immutable execution outputs.

This supports exact historical statements such as:

- activation 417 succeeded on its first Waking;
- activation 418 failed twice due to a transient network outcome and succeeded on retry 2;
- activation 419 produced a valid but rejected candidate;
- activation 420 was never completed because execution was interrupted;
- activation 421 was a revenant visit to the same Summon after control returned through a cycle;
- activation 422 reused an earlier exact result and therefore required no physical Waking.

Those distinctions should remain available in machine-readable provenance rather than reconstructed later from unstructured logs.

## Retry, revenance, and repeated execution

GIWRI distinguishes repetition caused by failure from repetition caused by graph traversal.

A **retry** is another Waking attempt for the same semantic activation after a retry-eligible failure. Retries address transient flakiness and do not consume recurrence budget.

A **revenance** is a new semantic visit to a Summon after an earlier activation of that Summon because control flow has returned to it. Revenance is a property of cyclic graph traversal.

This makes policies such as:

```text
retries = 2
revenances = 3
```

clear: two additional attempts may handle transient execution failure within one visit, while three later visits may be permitted by the control graph.

The distinction is also experimentally useful. GIWRI can measure whether retry 2 contributes meaningful recovery, whether the third pass through a revise/evaluate loop improves outcomes, and whether a particular failure mode should route to retry or to another branch entirely.

## Reuse is an experimental variable

Agentic graphs combine deterministic and nondeterministic work. GIWRI should not force all of it into one purity model.

At least three important behaviors exist:

### Exact substitution

For controlled processes such as compilation, deterministic rendering, or immutable downloads, a prior compatible success may substitute for physical execution.

### Always execute

For stochastic generation, optimization, search, or other processes where another sample is the point, identical declared inputs may intentionally produce another Waking.

### Prior evidence without substitution

A new stochastic attempt may still execute while receiving prior unsuccessful work as evidence. An agent might receive the same task and files plus a previous attempt that failed evaluation, allowing the new attempt to learn from it without treating the old result as reusable success.

The primitive questions are therefore separate:

1. **May a prior result substitute for this execution?**
2. **May prior results become evidence available to this execution?**

Keeping those questions separate allows independent replicates, iterative repair, deterministic reuse, and other experimental designs to coexist in one engine.

## Partial resume is part of the measurement model

Long-running experiments may contain hundreds or thousands of independent activations. If execution stops after 1,173 of 2,000 replicas have resolved, GIWRI should not conceptually restart the workflow.

It should reconstruct the wake list from recorded history.

```text
1173 resolved activations -> no work required
827 unresolved activations -> require planning/waking
```

This makes large empirical studies practical and prevents interruption from erasing completed evidence. It also means the statistics of a long campaign can be accumulated over durable observations rather than tied to one uninterrupted scheduler process.

## Measuring the graph

The initial measurement model should preserve raw execution/provenance evidence and derive metrics from it rather than encoding one canonical score.

Useful metric families include:

### Timing

- wall-clock duration distribution;
- execution-time distribution per Summon;
- queue-time distribution;
- mean, median, p90, p95, and p99 latency;
- time spent in retries;
- time spent in recurrence;
- critical-path contribution and frequency;
- time avoided through exact reuse.

### Traversal

- node visitation frequency;
- edge traversal frequency;
- node and edge coverage over a cohort;
- realized path-length distribution;
- distinct realized paths;
- branch probabilities;
- cycle-count distributions;
- probability of exhausting recurrence budgets;
- path concentration or entropy;
- rarely or never traversed graph regions.

### Failure and recovery

- organic execution-failure rate;
- structured contract-failure rate;
- valid negative-result rate;
- transient versus persistent failure classes;
- marginal recovery from each retry;
- recovery-path success rates;
- failure amplification into downstream work;
- unnecessary recomputation after failure.

### Resources and economics

- CPU/GPU time;
- memory;
- model tokens and API spend;
- storage generated and retained;
- network use where observable;
- cost per accepted terminal result;
- cost per additional unit of measured quality;
- resource amplification caused by retries, recurrence, or recovery branches.

The exact metrics can evolve. The raw evidence should remain durable enough to derive better ones later.

## Traversal density and graph shape

A large authored graph may have a much smaller effective graph under normal operation.

GIWRI should make it possible to distinguish several concepts that are often hidden inside one vague notion of coverage:

- **node coverage** — fraction of possible nodes visited by a run or cohort;
- **edge coverage** — fraction of possible control edges traversed;
- **weighted traversal density** — concentration of traffic on particular nodes or edges;
- **path diversity** — diversity of complete realized routes;
- **path entropy** — whether executions overwhelmingly follow one route or spread across many;
- **rare-region behavior** — graph regions that exist primarily for exceptional conditions.

A recovery branch that is never observed under ordinary workload is not necessarily useless. It may exist for a rare but important failure. That is where controlled perturbation becomes necessary.


### Visualization as a derived empirical projection

The same longitudinal measurements may support graph visualizations in addition to tables and dedicated statistical plots.

Examples include:

- region overlays derived from gate reachability, authority, rank, Expansion/Gather structure, or other static graph analyses;
- edge ornament or annotation derived from traversal probability;
- node ornament derived from completion/failure/retry/reuse statistics;
- background strata derived from parallel/topological rank;
- historical "ghost" geometry derived from statistics over earlier Ritual revisions;
- current execution motion layered over the static and longitudinal projections.

These visualizations remain **derived analytical views**. They do not become execution state and must not replace the underlying numerical/statistical evidence.

A graph surface that encodes failure rate, route probability, or resource demand should make the projection method, cohort, support, and uncertainty inspectable. Aesthetic encoding should not turn a noisy point estimate into apparent certainty.

This is particularly relevant to GIWRI's long-term GUI direction: visual ornament can be data-derived rather than invented, so dense interface "greebling" can carry real empirical meaning while remaining rebuildable from retained evidence.

## Controlled perturbation and fault campaigns

GIWRI's fault engine should allow the graph to become an experimental treatment subject without rewriting the Ritual itself.

Conceptually:

```text
Ritual + workload                      -> control cohort
Ritual + same workload + intervention -> treatment cohort
```

Interventions might inject transient failures, persistent activation failures, delays, malformed structured outcomes, resource constraints, worker termination, unavailable external effects, or other fixture-safe conditions.

Fault campaigns should be reproducible and recorded in provenance. Injected failures must be distinguishable from organic failures, especially when failure artifacts are retained as research or training evidence.

Randomized intervention selection should be derived from stable identities and campaign seed rather than Servitor scheduling order so changing concurrency does not silently change the treatment assignment.

Controlled perturbation allows questions such as:

- Does this recovery branch actually recover its intended failure class?
- Is a third retry worth its cost?
- Which graph regions are only exercised under injected failure?
- Does a graph fail gracefully as a service becomes less reliable?
- Which topology is more robust under the same failure regime?

Fault injection is therefore not merely chaos testing. It is one experimental method for studying graph architecture.

## Simulation and counterfactual graph analysis

Historical execution can support a later predictive model of the graph.

At first, this need not require sophisticated machine learning. Empirical distributions and Monte Carlo simulation may be sufficient for many questions.

Given observed node timing, failure, retry, branching, resource, and recurrence distributions, a simulator could estimate the consequences of proposed changes such as:

- reducing retry count from three to one;
- changing recurrence budget;
- adding or removing a recovery edge;
- moving an evaluator before an expensive operation;
- increasing stochastic fan-out;
- changing Servitor count;
- changing assumed network or model failure rate;
- removing an expensive rarely useful branch.

Simulation should never be presented as ground truth. GIWRI can report historical observations exactly; counterfactual predictions depend on assumptions and available evidence.

Predictions should therefore carry model provenance, uncertainty, and the evidence cohort used to construct them. When the real Ritual is later changed, observed results can be compared with prior predictions to measure and improve calibration.

The intended loop is:

> **observe -> characterize -> perturb -> simulate -> change -> observe again**

## Ablative workflow studies

Graph architecture itself can be studied by ablation.

A treatment may remove or alter:

- a control edge;
- a recovery path;
- an evaluator;
- a retry;
- a recurrence allowance;
- a prompt fragment;
- prior-failure evidence;
- a fan-out branch;
- a resource allowance;
- an ordering constraint;
- an intermediate artifact or context handoff.

The resulting graph can be compared against a preserved control under matched workload cohorts.

This is closely related to the broader Necro Engineering research program, but the experimental object is different. Ablative Reimplementation studies software implementation structure. **Ablative workflow studies** challenge the inherited structure of the agentic process itself.

A graph may contain complexity for good reasons. Ablation is not a deletion heuristic. It is an intervention used to test whether the claimed benefit of a structural element can be observed.

## A research program for agentic graph architecture

A long-term goal is to answer questions that are currently mostly addressed by intuition:

- When does iterative revision outperform independent parallel sampling?
- How quickly do evaluator/reviser loops exhibit diminishing returns?
- How should retry policy depend on failure class?
- What is the quality/cost frontier for fan-out width?
- When does showing previous failures help an agent, and when does it anchor later attempts?
- Where should evaluation occur in a graph?
- When are staged cheap evaluators better than one expensive evaluator?
- Which topologies are robust to model degradation, flaky tools, or external-service failures?
- How do graph depth and branching affect completion probability and latency variance?
- Which rare recovery structures are justified by adversarial treatment?
- Which graph motifs generalize across coding, rendering, simulation, scientific research, and other agentic workloads?

The research target is not "the best agent framework." It is **the empirical properties of graphs used to organize autonomous work**.

## Relationship to Necro Engineering

GIWRI remains semantically generic. It does not need node types called evaluator, repair agent, scorer, candidate, or control group.

Necro Engineering can use GIWRI as experimental infrastructure for workflow studies in the same way it uses software specimens for destructive maintenance research. This creates two complementary forms of self-interrogation:

- Necro Engineering can challenge GIWRI's implementation, tests, rules, and architecture.
- GIWRI can challenge the graph structures used to operate GIWRI and other agentic engineering systems.

As GIWRI itself accumulates workflow conventions, recovery paths, defaults, and old policies, it should be possible to ask whether those structures still have measurable justification rather than preserving them merely because they are inherited.

In Necroburough terms, this is the moment Skivrik discovers that the Index has accumulated enough ceremony to require its own evidence.

## Comparative research direction

The relevant prior art is broader than computer-science workflow engines.

Build systems, scientific workflow systems, durable orchestrators, and contemporary agent-graph frameworks provide important lessons about dependency identity, incremental reuse, retries, recovery, persistence, and control flow. But the stronger analogy for **empirical graph operation** may also lie in disciplines that have long treated process networks as systems to be instrumented, perturbed, controlled, optimized, and studied statistically.

A dedicated literature review should therefore examine not only software orchestration but also areas such as:

- process systems engineering;
- chemical process control and process-network optimization;
- reliability engineering;
- operations research and queueing networks;
- design of experiments;
- fault-tree and event-tree analysis;
- statistical process control;
- discrete-event simulation;
- system identification and uncertainty quantification.

This document does not yet claim that techniques from those fields transfer directly to agentic graphs. That is a research question. The point is to look for mature disciplines that already learned how to measure and intervene on complex process structures rather than assuming all relevant prior art will use the vocabulary of AI orchestration.

## Reference workflow problems

Before stabilizing the Ritual authoring format, GIWRI should maintain a suite of reference graph problems that expose important semantics and failure modes. Examples include:

1. deterministic diamond with exact incremental reuse;
2. wide stochastic fan-out with partial interruption and resume;
3. agent -> evaluator -> revise loop with bounded revenance;
4. transient flaky action with retries distinct from recurrence;
5. deterministic node revisited with identical inputs and exact reuse;
6. stochastic node revisited with identical inputs and forced execution;
7. stochastic repair node receiving a previous rejected attempt as evidence;
8. structured negative outcome distinct from process failure;
9. configurable retention of valuable versus worthless failed outputs;
10. rare recovery branch exercised only through fault injection;
11. human Vigil as a dedicated no-command branch decision;
12. two sibling edits of one immutable parent with private mutable descendants;
13. crash during wide fan-out around the authoritative result-record boundary;
14. simulation of retry, recurrence, fan-out, and topology changes against measured distributions.

These scenarios should eventually serve both as design fixtures and as the beginnings of a benchmark/conformance corpus for empirical graph engineering.

## Research posture

The central discipline is simple:

> **A graph edge, retry, branch, evaluator, loop, or recovery path is an engineering claim. Where practical, GIWRI should make that claim measurable.**

The system should preserve exact evidence about what happened, explicit assumptions about what it predicts, and enough intervention machinery to challenge the structure of the graph itself.

The workflow is not merely what GIWRI runs.

**The workflow is something GIWRI can study.**
