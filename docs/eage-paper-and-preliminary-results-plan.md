# Empirical Agentic Graph Engineering paper and preliminary-results plan

**Status:** research/publication planning artifact, not execution semantics  
**Scope:** publication strategy for Empirical Agentic Graph Engineering (EAGE), GIWRI's role as an operational substrate, and the minimum empirical evidence needed before presenting EAGE as a mature engineering practice rather than a purely conceptual proposal

Empirical Agentic Graph Engineering is likely large enough to justify a paper distinct from the GIWRI implementation paper or technical documentation.

The core thesis is not merely that agentic workflows can be represented as graphs. It is that **the graph itself should be treated as an experimentally tractable engineering object**: retries, evaluators, recovery paths, fan-out, recurrence, evidence handoffs, resource limits, and topology are engineering claims that can be observed, perturbed, ablated, compared, and revised using retained execution evidence.

GIWRI is valuable to this argument because it makes that practice concrete.

A paper that says only "agentic graphs should be studied empirically" risks reading as a position statement. A paper that can say **"here is an engineering practice, here is a tool that operationalizes it, here are concrete graph interventions, and here are preliminary measured results"** is substantially stronger.

The immediate research priority is therefore:

> **Pin GIWRI's architecture, implement enough of the evidence and execution substrate to run real studies, and obtain preliminary empirical results before treating the EAGE framing as publication-ready.**

---

## 1. Relationship between EAGE and GIWRI

EAGE and GIWRI should remain conceptually distinct.

- **EAGE** is the engineering/research practice: treat agentic computation graphs as systems whose structure can be measured and experimentally challenged.
- **GIWRI** is one concrete execution and evidence substrate designed to make that practice practical.

The EAGE argument should not depend on every reader adopting GIWRI.

Conversely, GIWRI should not bake EAGE-specific analytical roles into its execution ontology.

GIWRI remains semantically generic: agents, evaluators, scorers, optimizers, renderers, compilers, and other workflow meanings belong to the workflow definition and analysis layer, not to the kernel.

The clean relationship is:

> **EAGE motivates why graph execution evidence matters. GIWRI demonstrates one architecture that preserves enough evidence and control to study graphs empirically.**

---

## 2. Why the paper should follow architecture freeze rather than precede it

A premature EAGE paper would risk building its claims around unstable implementation semantics.

Several EAGE measurements depend directly on durable architectural distinctions:

- Activation versus Waking;
- retry versus revenance;
- exact substitution versus fresh execution;
- prior evidence visibility versus result reuse;
- authored graph structure versus realized traversal;
- mapped expansion membership versus scheduling concurrency;
- declared outcome versus process/contract failure;
- immutable evidence versus mutable external effects;
- recommendation/score evidence versus Promotion/selection;
- execution history versus physical payload residency.

If those distinctions move after experiments begin, longitudinal comparisons and reported metrics become harder to interpret.

The architecture-freeze work is therefore not merely implementation hygiene. It is part of making the later empirical results scientifically coherent.

The publication sequence should be:

```text
architecture reconciliation
        |
semantic/conformance fixtures
        |
minimal durable implementation
        |
reference EAGE workloads
        |
preliminary empirical studies
        |
EAGE paper
```

This does not require every planned GIWRI feature to ship before research begins. It requires the identities and evidence boundaries used in the studies to be stable enough that the observations mean the same thing throughout the experiment.

---

## 3. Minimum evidentiary bar for a strong EAGE paper

The first paper should not attempt to prove a universal theory of agentic graph design.

A credible initial contribution would establish that meaningful graph-level engineering questions can be operationalized and measured reproducibly.

At minimum, the experimental system should support enough evidence to demonstrate several of the following.

### 3.1 Retry value is measurable rather than heuristic

For a controlled workload and failure regime, measure:

- completion probability by retry ordinal;
- marginal recovery from retry 1, 2, 3, ...;
- time/cost amplification;
- differences between transient and persistent failure classes.

A useful result would show that one fixed retry count is not uniformly optimal and that typed failure evidence supports better policy than conventional "retry N times" defaults.

### 3.2 Recurrence has observable diminishing returns

For an agent -> evaluator -> revise loop, measure:

- quality/acceptance improvement by revenance count;
- latency/cost growth;
- fraction of runs that actually consume the full recurrence budget;
- conditions under which later passes regress, saturate, or remain useful.

The important distinction is that recurrence is a semantic revisit, not another physical retry of the same activation.

### 3.3 Fan-out width has a measurable quality/cost frontier

For stochastic sampling or candidate generation, compare widths such as:

```text
1, 2, 4, 8, 16, ...
```

against:

- probability of producing at least one acceptable result;
- quality of selected result;
- cost and latency;
- scheduler utilization;
- selection rate;
- diversity or redundancy among candidates where measurable.

The paper does not need a universal optimum. Showing a measurable workload-specific frontier is sufficient.

### 3.4 Evaluator placement can be experimentally challenged

Compare workflows with:

- only a final expensive evaluator;
- an early cheap gate plus final evaluator;
- repeated evaluation after every generation/revision;
- evaluator removal or relocation.

Measure whether the evaluator earns its compute and structural complexity through reduced downstream waste or improved final outcomes.

### 3.5 Recovery paths can be tested rather than trusted by inspection

Use controlled fault campaigns to exercise rare branches and measure:

- whether the intended recovery path is actually traversed;
- whether it restores useful terminal outcomes;
- how much latency/cost it adds;
- whether it introduces new failure modes.

This is especially important for paths that appear justified but are almost never exercised organically.

### 3.6 Prior-failure evidence can be separated from substitution

Run stochastic repair/revision tasks where a fresh attempt either:

- receives no previous failed attempt;
- receives previous failure as evidence;
- is incorrectly treated as reusable/substitutable.

Measure whether failure evidence improves later performance, anchors the agent to bad solutions, or has workload-dependent effects.

This showcases an architectural distinction that many workflow systems blur.

---

## 4. Reference workloads

The paper should include several workloads rather than rely on one anecdotal agent loop.

The exact suite can evolve, but the first credible set should span different graph motifs and degrees of nondeterminism.

Candidate families include:

1. **Deterministic incremental build/transform workflow**  
   Establishes clean reuse, invalidation, and causal explanation baselines.

2. **Agent generation -> evaluator -> bounded revision loop**  
   Exercises stochastic execution, recurrence, evaluator placement, prior-failure evidence, and selection.

3. **Wide stochastic fan-out with gather/selection**  
   Exercises mapped multiplicity, partial resume, concurrency separation, and quality/cost frontiers.

4. **Fault-injected recovery workflow**  
   Exercises typed failures, retry policy, rare recovery edges, and controlled perturbation.

5. **Substantial external specimen**  
   A real coding, scientific-data, rendering, simulation, or comparable workflow large enough that the graph structure is not toy-only.

Whenever possible, use workloads where outcome evaluation is independently measurable rather than entirely subjective.

---

## 5. Preliminary-results milestone

Before drafting the paper as a result paper rather than a position paper, GIWRI should be able to produce a small but defensible empirical corpus.

A reasonable minimum milestone is:

- one deterministic reference workflow with validated incremental/reuse behavior;
- one stochastic fan-out workflow with partial interruption/resume;
- one bounded agent/evaluator recurrence workflow;
- one typed retry/failure workflow;
- one fault campaign that exercises a normally rare recovery path;
- repeated cohorts large enough to estimate at least basic uncertainty rather than relying on single-run anecdotes;
- machine-readable evidence from which reported metrics can be recomputed;
- retained exact workflow-definition revisions and treatment configuration for every cohort;
- at least one graph ablation where removing or moving structure produces a measurable difference;
- at least one negative or null result where a seemingly useful structure does **not** justify itself empirically.

The null result is important.

EAGE should not look like a mechanism for generating post-hoc reasons that every graph modification is interesting. Its credibility improves if the first study includes interventions that simply fail to help.

---

## 6. Statistical and experimental posture

The paper should avoid overstating causal claims from observational traces alone.

Use the strongest available design for each question:

- randomized or keyed treatment assignment where practical;
- matched workload cohorts;
- explicit control and treatment graph revisions;
- fixed model/tool/runtime versions where needed;
- repeated independent stochastic runs;
- uncertainty intervals rather than only point estimates;
- preregistered or at least predeclared primary metrics for substantial experiments;
- explicit separation between exploratory analysis and confirmatory comparison;
- retained treatment provenance sufficient to reproduce cohort construction.

The paper should make clear when a conclusion is:

- directly observed;
- estimated statistically;
- simulated/counterfactual;
- causal under an intervention design;
- merely correlated in historical traces.

A core EAGE principle should be:

> **Preserve observations; make the assumptions behind interpretations visible.**

---

## 7. Likely paper contribution structure

A strong first paper could make contributions in four layers.

### Contribution A — EAGE framing

Define the problem:

Agentic systems increasingly consist of computation graphs whose structural choices — retries, loops, evaluators, branching, handoffs, recovery paths, fan-out, resource limits — are often inherited from convention or intuition despite having measurable effects on quality, reliability, latency, and cost.

Propose **Empirical Agentic Graph Engineering** as the practice of treating those structural choices as engineering hypotheses subject to observation and intervention.

### Contribution B — operational evidence model

Describe the minimal distinctions needed to study the graph coherently:

- semantic activation versus physical attempt;
- retry versus recurrence;
- fresh stochastic execution versus exact substitution;
- authored graph versus runtime expansion versus realized execution;
- structured result versus execution failure;
- immutable observations versus derived metrics;
- recommendation versus selection authority.

GIWRI provides the reference implementation, but these distinctions should be argued as generally useful rather than proprietary terminology.

### Contribution C — experimental methods

Demonstrate:

- graph ablation;
- controlled fault injection;
- cohort comparison;
- traversal/timing/resource measurement;
- partial resume without erasing completed evidence;
- simulation/counterfactual analysis only where assumptions are explicit.

### Contribution D — preliminary results

Present several concrete findings such as:

- marginal retry value under different failure classes;
- diminishing returns of recurrence;
- fan-out quality/cost trade-offs;
- evaluator placement effects;
- recovery-path value under faults;
- benefit or harm of exposing previous failures.

The findings need not be universal. The contribution is showing that these questions can be engineered and measured rather than left as orchestration folklore.

---

## 8. What the first paper should not claim

Avoid claims that:

- there is one optimal agentic graph topology;
- GIWRI is required for EAGE;
- graph metrics alone prove causal responsibility;
- simulator predictions are equivalent to observed runs;
- higher traversal coverage is automatically better;
- more retries, loops, evaluators, or fan-out are inherently wasteful;
- graph simplification is improvement by definition;
- every workflow domain shares the same quality function;
- architecture choices can be optimized without considering workload, model, tool, and resource context.

The first paper should establish a discipline and demonstrate leverage, not prematurely close the research space.

---

## 9. Relationship to the broader literature program

The EAGE paper should be informed by the existing cross-domain literature-review agenda and workflow-tooling failure matrix.

Relevant neighboring disciplines include:

- process mining;
- workflow nets and stochastic Petri nets;
- multistage manufacturing quality propagation;
- process systems engineering;
- reliability engineering;
- design of experiments;
- causal inference;
- queueing networks;
- discrete-event simulation;
- fault-tree/event-tree analysis;
- system identification;
- scientific-workflow provenance;
- contemporary LLM/agent workflow research.

The paper should be especially careful to distinguish genuinely new framing from techniques already well established in these fields.

A useful outcome is not necessarily "nobody has studied this before." A stronger and more defensible contribution may be:

> **Several mature disciplines already contain pieces of the required methodology; EAGE identifies their common relevance to agentic computation graphs and operationalizes those ideas in a graph engine designed for nondeterministic agent workflows.**

---

## 10. Near-term execution plan

The research sequence should prioritize evidence generation over further free-form architecture growth.

### Step 1 — complete current architecture blockers

Resolve the persistence/schema questions that directly affect experimental identity, especially mapped collection/gather occurrence semantics and remaining durable record identities.

### Step 2 — implement the minimal local evidence substrate

Build enough of GIWRI to execute reference graphs and retain exact machine-readable observations.

### Step 3 — implement reference workflows as executable fixtures

The fixtures already listed in the EAGE and failure-matrix documents should become runnable, versioned specimens rather than prose examples.

### Step 4 — run pilot cohorts

Use small cohorts to validate metrics, treatment assignment, instrumentation, and failure classification before expensive experiments.

### Step 5 — select 3–5 publication-grade studies

Prefer studies that exercise different structural mechanisms and have independently defensible outcome metrics.

### Step 6 — run confirmatory cohorts

Freeze definitions/treatments sufficiently to produce reproducible tables and plots.

### Step 7 — draft the EAGE paper around actual results

The paper should emerge from the evidence corpus rather than forcing experiments to fit a prewritten narrative.

---

## 11. Publication-readiness criterion

Treat the EAGE paper as ready to move from planning into serious drafting when all of the following are true:

1. GIWRI's relevant execution/evidence semantics are stable enough that reported identities will not be reinterpreted by an imminent architecture rewrite.
2. Reference workflows execute under versioned definitions with retained immutable evidence.
3. At least three distinct graph-level interventions have been run in repeated cohorts.
4. At least one intervention uses controlled fault injection or another explicit treatment rather than observational comparison alone.
5. At least one graph ablation produces a useful null/negative result.
6. Reported timing, traversal, failure, retry, recurrence, cost/resource, and selection measurements can be recomputed from retained raw evidence.
7. The literature review has identified the closest prior methods and narrowed novelty claims accordingly.
8. The paper can describe GIWRI as an **actual operational tool**, not merely a planned architecture.

The strategic principle is straightforward:

> **EAGE is much stronger when the paper can point to a working system and say: this is how we actually study the graph.**
