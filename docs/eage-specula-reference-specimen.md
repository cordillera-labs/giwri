# Specula as an EAGE reference specimen

**Status:** candidate reference specimen / experiment-design note  
**Scope:** evaluate whether Specula's domain-specific agent orchestration can be represented as a GIWRI Ritual and used as a high-value Empirical Agentic Graph Engineering (EAGE) specimen

## Why Specula matters

Specula is presented as a system for scaling formal specifications for autonomous bug finding in concurrent and distributed systems. Its domain-specific machinery is substantial: coding agents infer formal models and invariants, TLA+ specifications are model-checked, execution traces are compared against model behavior, and candidate violations are reproduced against implementation code.

The important EAGE observation is that the *agentic coordination layer* appears separable from that formal-methods machinery.

The public Specula workflow is explicitly staged:

```text
code-analysis
    -> spec-generation
    -> harness-generation
    -> validation-workflow
    -> bug-confirmation
```

Within those stages, counterexamples, trace mismatches, failed reproductions, candidate invariants, and other intermediate evidence drive further agent execution and revision. Those are graph/control/evidence concerns rather than TLA+-specific execution primitives.

A useful decomposition is therefore:

```text
SPECULA-SPECIFIC APPLICATION LOGIC

TLA+ specification generation
model checking
trace instrumentation / comparison
invariant checking
code-level bug reproduction
        |
        v
GENERIC AGENTIC ORCHESTRATION

generate / analyze
validate
branch on observed outcomes
feed counterevidence downstream
revise
repeat under bounded control
retain intermediate artifacts
confirm terminal claims
```

The first layer should remain Specula's domain logic. The second is plausibly representable using GIWRI's semantically generic graph execution/evidence model.

The claim to test is **not** that Specula is "really GIWRI" or that GIWRI replaces its formal-methods tools. The useful claim is narrower:

> **Specula appears to contain a domain-specific agentic orchestration layer that could be expressed as a GIWRI Ritual while retaining Specula's specialized formal-verification machinery as ordinary workflow actions and artifacts.**

## Why it is an unusually strong EAGE specimen

Many candidate agent workflows have weak or partly subjective terminal evaluation. Specula is attractive because formal verification provides comparatively objective intermediate and terminal evidence.

Potential measurable outcomes include:

- candidate bugs produced;
- independently confirmed code-level bugs;
- false-positive / failed-confirmation rate;
- distinct model-checker counterexamples;
- valid invariants retained or rejected;
- trace/model inconsistencies discovered;
- number of corrective revisions before confirmation or exhaustion;
- recurrence-budget exhaustion;
- wall-clock time;
- model/API token cost;
- model-checking cost;
- bug yield per unit cost;
- bug yield per graph traversal or corrective cycle;
- sensitivity to model choice;
- sensitivity to information passed across workflow boundaries.

A confirmed implementation-level reproduction gives a much stronger discussion target than an LLM judge score alone. That does not eliminate measurement ambiguity—the significance or uniqueness of bugs can still require interpretation—but it makes many graph-level comparisons substantially more defensible.

## The motivating EAGE question

Independent commentary on Specula has highlighted a tension that is directly relevant to EAGE: the system can achieve impressive bug-finding performance while the justification for its particular feedback architecture remains largely empirical and heuristic.

This is not necessarily a defect that must be repaired by deriving the orchestration graph from first principles. It is an opportunity for empirical engineering.

The key question becomes:

> **Which structural and control choices in the Specula graph actually account for measured bug-finding performance, reliability, and cost?**

That is an EAGE question.

## Candidate graph interventions

A GIWRI re-expression should first reproduce the intended Specula workflow closely enough to establish a baseline. Only then should graph interventions be treated as experimental treatments.

High-value intervention families include:

### Validation-stage ablation and placement

- remove trace validation;
- move trace validation before or after other checking stages;
- remove or relocate a validation gate;
- replace a validator with a cheaper or stronger alternative while holding other evidence fixed.

Question: **Which validation stages improve confirmed bug yield enough to justify their cost?**

### Corrective-recurrence budget

- vary maximum spec/invariant revision count;
- measure marginal benefit of recurrence 1, 2, 3, ...;
- distinguish productive correction from repeated correlated failure.

Question: **Where do additional corrective passes stop paying for themselves?**

### Counterexample information flow

- vary what counterexample information is returned to the revising agent;
- remove portions of trace/model discrepancy evidence;
- compare raw versus summarized counterexamples;
- alter whether previous failed invariants/specifications are visible.

Question: **What information must cross the corrective edge for later attempts to improve?**

### Bug-confirmation intervention

- remove confirmation as a treatment only in controlled experiments;
- move confirmation earlier/later where semantically possible;
- compare expensive full confirmation against staged cheaper gates.

Question: **How much terminal precision does confirmation contribute, and what is its cost?**

### Model/component substitution

- hold the graph and task cohort fixed while substituting agent models at selected nodes;
- compare homogeneous versus heterogeneous models across stages;
- test whether strong performance depends on one load-bearing component or on graph structure.

Question: **How much of observed performance belongs to component capability versus assembly structure?**

### Retry versus semantic recurrence

Where the existing implementation conflates repeated attempts, separate:

- retry of a failed physical execution;
- a new semantic revision produced because counterevidence returned through the graph.

Question: **Are apparent gains coming from transient execution recovery or from new semantic work?**

### Graph repartitioning

- merge adjacent agent stages;
- split a stage into separately observable analysis and transformation steps;
- alter boundaries while preserving domain tools and task cohort.

Question: **Does the current decomposition itself contribute to performance?**

### Prior-evidence visibility

- expose or hide earlier failed models/invariants/counterexamples;
- compare fresh execution against execution conditioned on retained negative evidence.

Question: **Does historical failure evidence improve correction, anchor future attempts, or both?**

## Baseline-equivalence requirement

A Specula-on-GIWRI experiment is only useful if the re-expression does not silently change the application under study.

Before interpreting intervention results, establish a baseline-equivalence envelope across a shared benchmark cohort:

1. preserve the same target repositories/tasks where practical;
2. use the same or explicitly matched model/tool configurations;
3. invoke the same Specula formal-methods tools rather than reimplementing them unnecessarily;
4. preserve prompts/skills/configuration as versioned project inputs;
5. preserve the same confirmation criteria;
6. compare bug yield, confirmation rate, recurrence behavior, and cost distributions between original orchestration and GIWRI orchestration;
7. treat discrepancies as migration findings rather than intervention effects.

Exact numerical equivalence is unlikely for stochastic agents. The goal is to establish that the GIWRI representation preserves the intended computation and falls within a defensible behavioral envelope before graph treatments begin.

## Evidence model

Specula maps naturally onto generic GIWRI evidence concepts:

| Specula artifact/event | Candidate generic representation |
|---|---|
| source repository / revision | declared immutable input |
| modeling guidance | versioned input artifact |
| modeling brief | output artifact |
| TLA+ spec / invariant set | output artifact / candidate state |
| model-checker counterexample | structured output artifact |
| execution trace | retained evidence artifact |
| trace/model discrepancy | structured negative result |
| revising agent invocation | new semantic activation when graph control returns |
| transient tool failure | failed Waking / retry-eligible execution failure where appropriate |
| candidate bug | structured result |
| code-level reproduction | downstream confirmation evidence |
| confirmed bug | terminal accepted outcome defined by the Ritual/application layer |

GIWRI should not gain node types called `model_checker`, `invariant_generator`, or `bug_confirmer`. These remain ordinary commands/actions with declared inputs and outputs.

## Why this strengthens the EAGE paper

Specula offers a particularly strong demonstration of the EAGE thesis because the system is already useful before EAGE touches it. The experiment is not "invent an agent graph and then show that graph experimentation is possible." It is:

> **Take an independently developed, high-performing agent workflow whose feedback architecture appears materially important, represent it on a generic evidence-preserving graph substrate, and determine which structural interventions measurably affect verified outcomes.**

That separates three contributions cleanly:

- **Specula:** specialized autonomous formal-verification application and domain tools;
- **GIWRI:** generic execution, identity, evidence, recurrence, and intervention substrate;
- **EAGE:** the experimental discipline used to characterize the orchestration graph itself.

This also gives the first EAGE paper a workload where "quality" is less dependent on subjective judging. Confirmed bugs, reproducible counterexamples, failed confirmations, and formal-tool outcomes provide independent structure in the dependent variables.

## Candidate role in the 3 x N evaluation

Specula should be considered a **high-value primary or secondary reference specimen**, depending on integration cost.

It could plausibly replace a toy generative/revision workflow in the initial workload set because it naturally combines:

- staged pipeline execution;
- agent-generated artifacts;
- verification;
- counterexample-driven corrective recurrence;
- conditional routing;
- heterogeneous deterministic and stochastic actions;
- retained negative evidence;
- terminal confirmation;
- objective-ish outcome measurement.

If integration is tractable, it is also a candidate for the **deep horizontal intervention campaign**, because multiple literature-grounded intervention families can be applied to one real artifact while measuring bug yield, confirmation, cost, and traversal.

## Open questions before adoption

- Is the complete automated Specula control flow explicit enough in the repository to reconstruct without relying on undocumented agent behavior?
- Which loops are implemented in orchestration code versus embedded inside agent prompts/skills?
- Can all important intermediate artifacts and routing outcomes be externalized without materially changing behavior?
- What benchmark subset is practical for repeated experimental cohorts given cost and runtime?
- How should duplicate or already-known bugs be scored?
- What constitutes independent confirmation of a "real" bug for publication-grade experiments?
- Which Specula bugs/tasks can be redistributed or reproduced cleanly?
- How stochastic are published results under repeated identical configurations?
- Can we separate graph effects from model-version drift strongly enough for longitudinal comparison?

## Immediate next step

Before committing Specula to the first EAGE experiment suite, perform a **workflow reconstruction audit** of the current Specula repository and paper:

1. enumerate every executable stage and nested corrective loop;
2. identify stage inputs/outputs and persisted artifacts;
3. identify branch conditions, retry policy, termination conditions, and implicit agent loops;
4. identify external effects and confirmation boundaries;
5. map each element to existing GIWRI primitives;
6. list any behavior that cannot currently be represented without a new generic primitive;
7. reject any proposed GIWRI primitive whose only justification is Specula-specific semantics.

The desired result is a representability verdict and a candidate Ritual graph, not a Specula-specific extension to the GIWRI kernel.
