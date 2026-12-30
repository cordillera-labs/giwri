# Empirical Agentic Graph Engineering paper and preliminary-results plan

**Status:** research/publication planning artifact, not execution semantics  
**Scope:** publication strategy for Empirical Agentic Graph Engineering (EAGE), GIWRI's role as an operational substrate, and the minimum empirical evidence needed before presenting EAGE as a mature engineering practice rather than a purely conceptual proposal

Empirical Agentic Graph Engineering is likely large enough to justify a paper distinct from the GIWRI implementation paper or technical documentation.

The core thesis is not merely that agentic workflows can be represented as graphs. It is that **the graph itself should be treated as an experimentally tractable engineering object**: retries, evaluators, recovery paths, fan-out, recurrence, evidence handoffs, resource limits, and topology are engineering claims that can be observed, perturbed, ablated, compared, and revised using retained execution evidence.

The stronger discipline-level claim is that recent work already performs many such experiments independently—topology ablations, decomposition sweeps, fault injection, component replacement, evaluator interventions, retry/recovery studies, graph reconstruction, boundedness analysis, and architecture evolution—but usually as bespoke research machinery. EAGE names and organizes the common practice: a shared object of study, structural vocabulary, experimental methods, evidence model, and reusable tooling.

GIWRI is valuable to this argument because it makes that practice concrete. It demonstrates that heterogeneous workflow structures and heterogeneous interventions can share one semantically generic execution/evidence substrate rather than requiring a purpose-built harness for each study.

A paper that says only "agentic graphs should be studied empirically" risks reading as a position statement. A paper that can say **"here is an engineering discipline, here is its structural vocabulary and experimental toolbox, here is a generic tool that operationalizes it, and here are multiple interventions applied across multiple real workflow structures"** is substantially stronger.

The immediate research priority is therefore:

> **Pin GIWRI's architecture, implement enough of the evidence and execution substrate to run real studies, and obtain preliminary empirical results before treating the EAGE framing as publication-ready.**

---

## 1. Relationship between EAGE and GIWRI

EAGE and GIWRI should remain conceptually distinct.

- **EAGE** is the engineering/research practice: treat agentic computation graphs as systems whose structure can be measured and experimentally challenged.
- **GIWRI** is one concrete execution and evidence substrate designed to make that practice practical.

The EAGE argument should not depend on every reader adopting GIWRI. Conversely, GIWRI should not bake EAGE-specific analytical roles into its execution ontology.

GIWRI remains semantically generic: agents, evaluators, scorers, optimizers, renderers, compilers, and other workflow meanings belong to the workflow definition and analysis layer, not to the kernel.

The clean relationship is:

> **EAGE motivates why graph execution evidence matters. GIWRI demonstrates one architecture that preserves enough evidence and control to study graphs empirically.**

### 1.1 The structured-graph substrate is now an explicit prior-work claim

The April 2026 position/design paper **From Agent Loops to Structured Graphs: A Scheduler-Theoretic Framework for LLM Agent Execution** is important because it independently argues for much of the substrate-level direction that makes GIWRI useful: explicit graph execution instead of opaque loop control, immutable plan versions, separation of planning/execution/recovery, bounded escalation, inspectable scheduling, and an attributable experimental framework.

This should narrow GIWRI novelty claims rather than weaken the project. The paper explicitly presents a theoretical framework, design analysis, formal specification, and experimental protocol **without a production implementation or empirical results**. It is therefore unusually clean evidence for the statement:

> **A GIWRI-like substrate should exist; GIWRI's job is to actually build one, make its semantics durable enough for empirical work, and demonstrate the engineering practice on real executions.**

The distinction to preserve is:

```text
Structured-graph position/design work
    -> argues that explicit, immutable, bounded, inspectable graph execution is desirable

GIWRI
    -> implements a semantically generic durable execution/evidence substrate with those concerns made operational

EAGE
    -> asks how engineers empirically test whether the resulting graph structure, control policy, recovery behavior, and revisions are justified
```

This is a favorable positioning result. We should not claim novelty for the idea that agent loops should become explicit graphs, that recovery should be bounded, or that execution plans should be attributable. We can instead show that the surrounding literature is converging on the need for exactly the kind of substrate GIWRI is intended to provide.

---

## 2. Why empirical characterization is an engineering problem

Agentic software makes empirical characterization unusually central to ordinary system design because important component and system-level behavior cannot be established from implementation semantics alone.

Mature physical engineering disciplines do not require every engineer to rediscover the properties of every material and component used in every artifact. Much experimental work has already been accumulated into material properties, component ratings, validated models, standard tests, operating envelopes, and known failure modes. An engineer may instrument an unusual assembly without needing to re-characterize the alloy from which every member is made.

Agentic systems presently have much less of that luxury. Engineers often need to characterize both:

1. **components** — model, prompt, evaluator, tool-use, routing, and recovery behavior under a specified context and workload regime; and
2. **assemblies** — the emergent behavior produced when those components are arranged into a particular computation graph.

This is not an argument that software engineering was previously "not engineering," nor that every agent workflow requires exhaustive experimentation. It is a narrower maturity claim:

> **As agentic software incorporates increasingly stochastic and context-dependent components, empirical characterization becomes part of routine system design rather than an activity confined to model research.**

The long-term goal of EAGE is not to make every engineer run enormous experimental campaigns forever. A maturing discipline should accumulate enough compatible evidence that some properties of components, motifs, recovery structures, and operating regimes become reusable engineering knowledge. Fresh experiments should increasingly be reserved for genuinely uncertain assembly behavior.

This gives retained evidence two scales of value:

- **within-artifact longitudinal evidence:** successive graph revisions and interventions inform the next design of the same system;
- **cross-artifact characterization:** compatible observations across workflows may eventually support reusable empirical envelopes for recurring components and graph motifs.

EAGE should remain conservative about transfer. Agent behavior is highly conditional on workload, model, prompt, context, tools, and upstream evidence. The aim is cumulative characterization with visible conditions and uncertainty, not context-free universal ratings.

---

## 3. EAGE's object, vocabulary, methods, and practice

### 3.1 Object: agentic computation graphs

The object of engineering includes:

- authored graph structure;
- statically recovered dependency structure when the graph originates in ordinary agent code;
- declared runtime expansion sites;
- realized traversal and activation/attempt history;
- artifacts and state passed between activations;
- control outcomes, retries, recurrence, recovery, and termination;
- resource/cost observations;
- exact graph-definition revisions and longitudinal descendants.

The distinction between these representations matters. Recent work such as **AgentFlow** shows that a framework-independent dependency graph can be statically reconstructed from heterogeneous agent programs. EAGE should therefore distinguish at least:

```text
authored agent program / graph
        -> statically recovered dependency graph
        -> runtime-realized execution graph / trace
```

GIWRI normally begins with an explicit authored execution representation, but EAGE as a discipline need not require that all source systems do.

### 3.2 Vocabulary: composable graph motifs and control mechanisms

The paper should use the dedicated taxonomy ledger in `eage-taxonomy-and-literature-matrix.md` rather than force all recurring behavior into one flat list of workflow "types."

Structural motifs include pipeline, fan-out/gather, hierarchical decomposition, diversification/selection, verification, corrective recurrence/refinement, redundant replication, merge/synthesis, and shared-artifact coordination.

Separate control/realization mechanisms include conditional routing, recovery routing, retry, mapped expansion, supervisor steering, runtime adaptive routing, runtime topology adaptation, budget termination, and feedback-path boundedness.

Separate longitudinal mechanisms include descendant generation, evaluation/qualification, promotion/gating, historical evidence reuse, experience distillation, component-level credit attribution, and architecture evolution.

The taxonomy is deliberately composable and non-exhaustive. Identical graph shapes can serve different semantic purposes and imply different statistical assumptions.

### 3.3 Methods: interventions and analyses

EAGE's toolbox includes methods already appearing independently in the literature, such as:

- node or edge ablation;
- component replacement;
- decomposition/repartitioning sweeps;
- topology and information-flow modification;
- evaluator insertion, removal, replacement, or relocation;
- controlled fault injection;
- retry/recovery-policy modification;
- recurrence-budget modification;
- fan-out/resource sweeps;
- fixed-evidence replay where valid;
- promotion/gating interventions;
- longitudinal descendant comparison;
- graph/static-dependency reconstruction;
- feedback-path boundedness analysis;
- traversal reconstruction and failure-onset localization;
- failure attribution;
- component-level longitudinal credit attribution;
- architectural proxy/metric validation.

The paper should not claim invention of each intervention or analysis. The contribution is recognizing them as reusable methods applied to a common engineering object under a common evidence discipline.

### 3.4 Practice: evidence-preserving experimental engineering

```text
identify graph structure
        |
preserve exact execution evidence
        |
declare intervention / treatment
        |
execute controlled variants
        |
measure outcomes and realized traversal
        |
retain positive, negative, and null evidence
        |
revise the engineering artifact
```

GIWRI operationalizes this practice without needing to know whether a node is an evaluator, planner, compiler, renderer, reviewer, or optimizer.

---

## 4. Why the paper should follow architecture freeze rather than precede it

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

If those distinctions move after experiments begin, longitudinal comparisons and reported metrics become harder to interpret. The architecture-freeze work is therefore part of making later empirical results scientifically coherent.

The publication sequence remains:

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

---

## 5. Evaluation strategy: a 3 x N demonstration

### 5.1 Horizontal axis: method diversity on one engineering artifact

Choose one moderately rich reference workflow and apply multiple intervention families to the **same evolving artifact**. The point is not that any individual intervention is novel. The point is that methods currently appearing as separate research studies become a reusable engineering toolbox.

Candidate interventions include edge/node ablation, decomposition/repartitioning, evaluator replacement or relocation, controlled fault injection, retry/recovery changes, fan-out/resource changes, component replacement, information-flow changes, and where useful promotion/gating or budget-termination changes.

An intervention succeeds as a demonstration if it produces an interpretable measurable effect—or a defensible null result—on quality, reliability, cost, latency, traversal, recovery, variance, or another predeclared observable. It does **not** need to produce a novel state-of-the-art optimization result.

Null and negative results are desirable because EAGE is an empirical engineering practice, not a mechanism for post-hoc justification of every structural change.

### 5.2 Vertical axis: workflow diversity

Use at least three structurally different workflows composed from different motif mixtures:

1. **Engineering/review workflow** — hierarchical decomposition + mapped fan-out + verification + conditional recovery;
2. **Generative/problem-solving workflow** — diversification + selection + bounded corrective refinement;
3. **Longitudinal/self-modifying workflow** — evaluation + explicit descendant generation + retained historical evidence + advancement/selection.

The central empirical question is:

> **Can one generic experimental substrate represent heterogeneous real agentic workflows, apply heterogeneous graph interventions, preserve comparable evidence, and expose measurable consequences without encoding domain semantics?**

---

## 6. Minimum evidentiary bar for a strong EAGE paper

A credible first paper should establish that meaningful graph-level engineering questions can be operationalized and measured reproducibly.

Candidate experiments include retry-value curves, recurrence diminishing returns, fan-out quality/cost frontiers, evaluator-placement interventions, recovery-path fault campaigns, decomposition/repartitioning, prior-failure-evidence treatments, boundedness/termination checks, and one architectural-proxy validation where a structural metric is compared against actual execution cost or outcome.

The findings need not be universal and need not all be novel. The publication contribution is the coherent practice and substrate.

---

## 7. Reference workloads

Candidate families remain:

1. **Engineering/review specimen** — decomposition, mapped fan-out, validation/verification, partial failures, retry, conditional redispatch, artifact preservation, and effects. A Corpbook-like workflow remains a strong candidate.
2. **Agent generation -> evaluator -> bounded revision specimen** — stochastic execution, recurrence, evaluator placement, prior-failure evidence, and selection.
3. **Longitudinal/self-modifying specimen** — explicit graph/project descendants, evaluation evidence, prompt/config/workflow modification as ordinary project artifacts, advancement policy, and potentially component-level credit attribution. Praxist/OptiMAS/MASkills-like structures are useful representability targets without importing domain-specific semantics into GIWRI.
4. **Deterministic incremental baseline** — clean reuse, invalidation, and causal explanation baselines.

Whenever possible, use workloads where outcome evaluation is independently measurable rather than entirely subjective.

---

## 8. Preliminary-results milestone

Before drafting the paper as a result paper rather than a position paper, GIWRI should produce a defensible empirical corpus with:

- at least three structurally distinct workflow specimens;
- one primary workflow receiving several distinct intervention families;
- one deterministic reference workflow with validated incremental/reuse behavior;
- one stochastic fan-out workflow with partial interruption/resume;
- one bounded agent/evaluator recurrence workflow;
- one typed retry/failure workflow;
- one fault campaign exercising a normally rare recovery path;
- repeated cohorts large enough to estimate basic uncertainty;
- machine-readable evidence from which reported metrics can be recomputed;
- retained exact workflow-definition revisions and treatment configuration;
- at least one graph ablation producing a measurable difference;
- at least one useful negative/null intervention;
- at least one demonstration that distinguishes authored/recovered structure from realized traversal or otherwise validates the representation/evidence model.

Roadmap alignment is explicit:

- **Milestone 5** supplies the bounded conditional/recurrent control needed by the paper's reference workflows.
- **Milestone 6** is the research-capable longitudinal boundary: pilot cohorts, treatment comparisons, basic uncertainty, and recomputable experimental reports can begin there.
- **Milestone 7** is the intended publication-readiness tooling boundary because it adds the controlled fault campaigns already present in this minimum evidentiary bar.

This is a sequencing claim about tooling, not a claim that milestone completion automatically produces publishable results. The paper still waits on the actual evidence corpus.

---

## 9. Statistical and experimental posture

Use the strongest available design for each question: randomized/keyed treatment assignment where practical, matched workload cohorts, explicit control/treatment graph revisions, fixed model/tool/runtime versions where needed, repeated stochastic runs with dependence assumptions explicit, uncertainty intervals, predeclared metrics for substantial experiments, and retained treatment provenance.

A crucial methodological rule is:

> **Multiplicity is not independence.**

Parallel agents, repeated candidates, retries, evaluators, and repeated runs may share models, prompts, contexts, tools, upstream evidence, or workload characteristics and therefore exhibit correlated failures or outcomes.

The paper should make clear when a conclusion is directly observed, estimated statistically, simulated/counterfactual, causal under an intervention design, or merely correlated in historical traces.

A core principle remains:

> **Preserve observations; make the assumptions behind interpretations visible.**

Recent trajectory-monitoring work strengthens this point: failed runs can contain valid prefixes before the first unrecovered critical error, so a terminal failure label should not erase temporal structure inside the trace.

---

## 10. Likely paper contribution structure

### Contribution A — EAGE framing

Define **Empirical Agentic Graph Engineering** as the practice of treating structural choices in agentic computation graphs as engineering hypotheses subject to observation, controlled intervention, and longitudinal revision.

### Contribution B — graph vocabulary

Provide a practical, composable vocabulary separating structural motifs, control/realization mechanisms, and longitudinal mechanisms.

### Contribution C — operational evidence model

Describe the minimal distinctions needed to study graphs coherently: semantic activation versus physical attempt; retry versus recurrence; fresh stochastic execution versus exact substitution; authored/recovered graph versus runtime expansion versus realized execution; structured result versus execution failure; immutable observations versus derived metrics; and recommendation versus selection authority.

### Contribution D — reusable experimental toolbox

Show that methods currently scattered across bespoke studies—ablation, controlled faults, repartitioning, component replacement, evaluator interventions, resource/fan-out sweeps, boundedness analysis, trace reconstruction, and longitudinal comparison—can be applied through one common experimental practice.

### Contribution E — GIWRI and empirical demonstration

Present GIWRI as a **working reference implementation** of the substrate and use the 3 x N evaluation to demonstrate method diversity and workflow/motif diversity. This implementation-and-evidence contribution is especially important because closely adjacent structured-graph work currently remains at the design/position level.

---

## 11. Related-work framing

The related-work section should not argue that nobody has previously performed graph-level agent experiments or argued for explicit graph execution. The emerging literature increasingly demonstrates the opposite.

The stronger framing is:

> **Researchers are already performing EAGE-like experiments, but largely as bespoke studies implemented independently rather than as instances of a common experimental engineering discipline.**

Recent work now occupies several neighboring layers:

- **explicit graph substrate / scheduler design:** *From Agent Loops to Structured Graphs* argues for explicit immutable plans, bounded recovery, inspectable scheduling, and attributable experiments, but is explicitly a position/design proposal without a production implementation or empirical results;
- **static graph recovery:** *AgentFlow* reconstructs framework-independent dependency graphs from ordinary agent programs;
- **boundedness and loop safety:** *When Agents Do Not Stop* finds real unbounded feedback-path failures and introduces graph-based static boundedness analysis;
- **topology and information-flow intervention:** E2-Explainer, Interaction Tax, Traffic Modelling, GRAFT, K-GAT, RGA-Designer, Codebook Agent;
- **fault injection and observability:** AgentChaos, AGENTCHAOSBENCH, llmmas-otel;
- **trace/traversal and failure analysis:** Graphectory, Automata from Agent Traces, LEDGER, Adaptive Influence Graphs, Parsing the Stream, observable-trajectory monitoring;
- **longitudinal harness/system evolution:** Praxist, OptiMAS, FlowScout, FlowEvo, StarHarness, HarnessEvolve, SafeEvolve, MASkills;
- **evaluation and stopping policy:** candidate-selection studies, ACES, EarlyEval.

The background should map prior papers onto both graph structures studied and experimental/analytical methods performed. This makes visible that apparently separate research contributions repeatedly reconstruct subsets of the same machinery: workflow representation, execution identity, repeated trials, trajectory capture, artifact preservation, intervention machinery, variant identity, outcome collection, and historical comparison.

The novelty claim is not ownership of those individual techniques or of explicit graph execution. It is their synthesis into a coherent empirical engineering discipline and the demonstration that much of the toolbox can run on one semantically generic, implemented substrate.

A defensible contribution statement is:

> **Several mature disciplines and recent agent-system studies already contain pieces of the required methodology, and recent scheduler-theoretic work explicitly argues for a structured graph substrate. EAGE identifies their common relevance to agentic computation graphs; GIWRI implements a generic substrate on which those engineering questions can be asked repeatedly rather than rebuilt as one-off research infrastructure.**

---

## 12. What the first paper should not claim

Avoid claims that:

- there is one optimal agentic graph topology;
- GIWRI is required for EAGE;
- explicit graph execution itself is novel to GIWRI;
- immutable plan versions or bounded recovery are novel GIWRI concepts;
- EAGE invented ablation, fault injection, design of experiments, static graph analysis, or other established methods;
- the proposed motif vocabulary is exhaustive or uniquely correct;
- graph metrics or architectural proxies automatically measure what their names suggest;
- graph metrics alone prove causal responsibility;
- simulator predictions are equivalent to observed runs;
- higher traversal coverage is automatically better;
- more retries, loops, evaluators, or fan-out are inherently wasteful;
- graph simplification is improvement by definition;
- every workflow domain shares the same quality function;
- component or motif behavior transfers across contexts without qualification;
- architecture choices can be optimized without considering workload, model, tool, and resource context.

---

## 13. Draft paper outline

### 1. Introduction

- Agentic software increasingly exposes system behavior that cannot be inferred reliably from implementation structure alone.
- Agents make construction cheap faster than they make engineering knowledge cheap.
- Recent papers independently perform ordinary graph-level engineering questions as bespoke research studies.
- Explicit structured-graph execution is itself now an articulated design direction, but the experimental apparatus has not yet become infrastructure.
- Define EAGE and state contributions.

### 2. Background and motivating prior work

- Agentic workflows as computation graphs.
- Agent loops versus explicit structured-graph execution; scheduler-theoretic position work.
- Static recovery of dependency graphs from agent programs.
- Examples of one-off topology, decomposition, fault, evaluator, boundedness, retry/recovery, trace, and workflow-evolution studies.
- Cross-domain methodological antecedents.
- Gap: fragmented experimental infrastructure and terminology rather than absence of experiments.

### 3. Agentic computation graph taxonomy

- Structural motifs.
- Control/realization mechanisms.
- Longitudinal mechanisms.
- Static/recovered versus authored versus realized graph representations.
- Separate structural shape from semantic purpose.

### 4. Empirical Agentic Graph Engineering

- Object of study.
- Intervention and analysis families.
- Controls/treatments and graph revision identity.
- Longitudinal evidence.
- Statistical dependence and uncertainty.
- Preserve observations; recompute interpretations.

### 5. GIWRI: an operational substrate

- Why generic execution semantics matter.
- Definition/execution identity.
- Activation versus attempt.
- mapped expansion and gather.
- immutable artifacts/state and effects.
- retry versus recurrence.
- provenance/evidence retention.
- Explicitly contrast implemented GIWRI capabilities with structured-graph design proposals without claiming the latter did not anticipate them.
- Explicitly state what GIWRI does not semantically know.

### 6. Experimental design

- 3 x N matrix.
- Three workflow specimens and motif compositions.
- Deep intervention campaign on the primary specimen.
- Smaller cross-workflow interventions.
- Outcome metrics, cohorts, controls, treatment assignment, and uncertainty.

### 7. Results

- Intervention effects on the primary workflow.
- Cross-workflow representability and intervention results.
- At least one null/negative intervention.
- Cost/reliability/quality/traversal tradeoffs.
- Demonstrate recomputation from retained evidence.

### 8. Discussion

- What becomes routine engineering rather than one-off research.
- Limits of transfer across models/workloads.
- Toward accumulated component and motif characterization.
- What EAGE does and does not standardize.
- Threats to validity.

### 9. Related work

- Organize by graph representation/substrate, motifs, and experimental methods rather than chronology alone.
- Distinguish EAGE synthesis/tooling contribution from individual prior techniques.

### 10. Conclusion

- Agentic computation graphs are engineering artifacts whose structural claims can be tested.
- EAGE provides shared vocabulary, methods, evidence discipline, and an operational reference tool.
- The long-term objective is cumulative engineering knowledge, not perpetual rediscovery.

---

## 14. Near-term execution plan

The research sequence should prioritize evidence generation over infrastructure breadth.

### Step 1 — finish the V1 execution substrate through Milestone 4

Close the remaining execution-contract/reuse work, implement declared mapped expansion/Gather, and keep the exact execution/evidence identities used by experiments stable enough that later cohorts retain one interpretation.

### Step 2 — land Milestone 5 research-capable control flow

**[Superseded wording, 2026-11-27]** GIWRI realizes conditional and recovery paths through consumer-declared admission, not producer routing; "routing" here names the research category ([`../agent-plans/2026-11-07-consumer-declared-admission.md`](../../agent-plans/2026-11-07-consumer-declared-admission.md)).

Implement conditional routing/recovery and bounded revenance so the reference suite can represent evaluator-driven correction, recovery paths, and recurrence-budget interventions rather than restricting the paper to DAG-shaped specimens.

### Step 3 — land Milestone 6 longitudinal analysis and run pilot cohorts

Build the analysis path from authoritative GIWRI evidence to versioned cohorts, treatments, metrics, uncertainty estimates, and longitudinal comparisons. Implement the initial reference workflows and use small cohorts to validate instrumentation, dependence assumptions, treatment assignment, failure classification, and the practical 3 x N design.

### Step 4 — formalize the motif/intervention taxonomy against the literature corpus

In parallel with implementation and pilots, code existing and newly surfaced agentic systems by recurring structural motifs and experimental intervention families. Maintain `eage-taxonomy-and-literature-matrix.md` as the canonical coding ledger, and add newly surfaced categories only when they distinguish recurring engineering questions rather than forcing examples into the initial taxonomy. The September 2026 additions requiring explicit coding include static dependency recovery, feedback-path boundedness analysis, component-level longitudinal credit attribution, failure-onset localization, and architectural proxy/metric validation.

### Step 5 — land Milestone 7 fault campaigns and select publication-grade interventions

Add reproducible controlled-fault campaigns, then choose a set of intervention families that exercise different structural mechanisms and evidence requirements. Ordinary graph edits such as ablation, evaluator movement, repartitioning, component replacement, retry changes, and recurrence-budget changes remain explicit versioned treatment revisions rather than requiring bespoke kernel primitives.

### Step 6 — run confirmatory cohorts

Freeze definitions, treatment assignments, runtime/resource conditions, and primary metrics sufficiently to produce reproducible tables and plots. Include the required controlled fault campaign, multiple intervention families on the primary workflow, cross-workflow demonstrations, and at least one useful null/negative result.

### Step 7 — draft the EAGE paper around actual results

Milestone 7 is the intended tooling cutoff for the first result paper. Subsequent storage/lifecycle/gate/daemon/self-hosting milestones are not publication prerequisites unless the experiments expose a concrete dependency on them.

---

## 15. Publication-readiness criterion

**Roadmap Milestone 6 is the research-capable boundary; Milestone 7 is the intended publication-readiness tooling boundary.** Treat the EAGE paper as ready to move from planning into serious drafting when Milestone 7's relevant tooling is available **and** all of the following evidence conditions are true:

1. GIWRI's relevant execution/evidence semantics are stable enough that reported identities will not be reinterpreted by an imminent architecture rewrite.
2. Reference workflows execute under versioned definitions with retained immutable evidence.
3. At least three structurally distinct workflow specimens demonstrate meaningful motif diversity.
4. One primary workflow has received multiple distinct graph-level intervention families under repeated cohorts.
5. At least one intervention uses controlled fault injection or another explicit treatment rather than observational comparison alone.
6. At least one graph intervention produces a useful null/negative result.
7. Reported timing, traversal, failure, retry, recurrence, cost/resource, and selection measurements can be recomputed from retained raw evidence.
8. The literature review has mapped recurring motifs, graph-representation layers, and intervention/analysis methods and narrowed novelty claims accordingly.
9. The paper can describe GIWRI as an **actual operational tool**, not merely a planned architecture.
10. The GIWRI section can demonstrate concrete implemented behavior beyond what adjacent structured-graph position/design papers propose conceptually.

The strategic principle is straightforward:

> **EAGE is much stronger when the paper can point to a working system and say: this is how we actually study the graph.**