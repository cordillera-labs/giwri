# Empirical Agentic Graph Engineering paper and preliminary-results plan

**Status:** research/publication planning artifact, not execution semantics  
**Scope:** publication strategy for Empirical Agentic Graph Engineering (EAGE), GIWRI's role as an operational substrate, and the minimum empirical evidence needed before presenting EAGE as a mature engineering practice rather than a purely conceptual proposal

Empirical Agentic Graph Engineering is likely large enough to justify a paper distinct from the GIWRI implementation paper or technical documentation.

The core thesis is not merely that agentic workflows can be represented as graphs. It is that **the graph itself should be treated as an experimentally tractable engineering object**: retries, evaluators, recovery paths, fan-out, recurrence, evidence handoffs, resource limits, and topology are engineering claims that can be observed, perturbed, ablated, compared, and revised using retained execution evidence.

The stronger discipline-level claim is that recent work already performs many such experiments independently—topology ablations, decomposition sweeps, fault injection, component replacement, evaluator interventions, retry/recovery studies, and architecture evolution—but usually as bespoke research machinery. EAGE names and organizes the common practice: a shared object of study, structural vocabulary, experimental methods, evidence model, and reusable tooling.

GIWRI is valuable to this argument because it makes that practice concrete. It demonstrates that heterogeneous workflow structures and heterogeneous interventions can share one semantically generic execution/evidence substrate rather than requiring a purpose-built harness for each study.

A paper that says only "agentic graphs should be studied empirically" risks reading as a position statement. A paper that can say **"here is an engineering discipline, here is its structural vocabulary and experimental toolbox, here is a generic tool that operationalizes it, and here are multiple interventions applied across multiple real workflow structures"** is substantially stronger.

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

## 2. Why empirical characterization is an engineering problem

Agentic software makes empirical characterization unusually central to ordinary system design because important component and system-level behavior cannot be established from implementation semantics alone.

Mature physical engineering disciplines do not require every engineer to rediscover the properties of every material and component used in every artifact. Much experimental work has already been accumulated into material properties, component ratings, validated models, standard tests, operating envelopes, and known failure modes. An engineer may instrument an unusual assembly without needing to re-characterize the alloy from which every member is made.

Agentic systems presently have much less of that luxury. Engineers often need to characterize both:

1. **components** — model, prompt, evaluator, tool-use, routing, and recovery behavior under a specified context and workload regime; and
2. **assemblies** — the emergent behavior produced when those components are arranged into a particular computation graph.

This is not an argument that software engineering was previously "not engineering," nor that every agent workflow requires exhaustive experimentation. It is a narrower maturity claim:

> **As agentic software incorporates increasingly stochastic and context-dependent components, empirical characterization becomes part of routine system design rather than an activity confined to model research.**

The long-term goal of EAGE is therefore not to make every engineer run enormous experimental campaigns forever. A maturing discipline should accumulate enough compatible evidence that some properties of components, motifs, recovery structures, and operating regimes become reusable engineering knowledge. Over time, engineers should be able to reserve fresh experiments for genuinely uncertain assembly behavior rather than repeatedly rediscovering already well-characterized effects.

This gives retained evidence two scales of value:

- **within-artifact longitudinal evidence:** successive graph revisions and interventions inform the next design of the same system;
- **cross-artifact characterization:** compatible observations across workflows may eventually support reusable empirical envelopes for recurring components and graph motifs.

EAGE should remain conservative about when such evidence transfers. Agent behavior is highly conditional on workload, model, prompt, context, tools, and upstream evidence. The aim is cumulative characterization with visible conditions and uncertainty, not context-free universal ratings.

---

## 3. EAGE's object, vocabulary, methods, and practice

The paper should present EAGE as a coherent discipline with four linked layers.

### 3.1 Object: agentic computation graphs

The object of engineering is the agentic computation graph, including:

- authored graph structure;
- declared runtime expansion sites;
- realized traversal and activation/attempt history;
- artifacts and state passed between activations;
- control outcomes, retries, recurrence, and recovery;
- resource/cost observations;
- exact graph-definition revisions and longitudinal descendants.

### 3.2 Vocabulary: composable graph motifs

The paper should introduce a deliberately non-exhaustive taxonomy of **agentic computation graph motifs**. These are recurring structural patterns, not mutually exclusive workflow classes and not GIWRI kernel node types.

Initial motif candidates include:

- **pipeline** — staged transformation;
- **fan-out / gather** — repeated or specialized parallel work followed by collection;
- **hierarchical decomposition** — one stage partitions work into subordinate worksets;
- **diversification / selection** — alternative candidates are generated and one or more are selected;
- **verification** — one or more checks challenge an upstream claim or artifact;
- **conditional routing / recovery** — observed state selects a downstream or recovery path;
- **corrective recurrence / refinement** — evaluation routes an artifact through bounded semantic revision;
- **longitudinal evolution** — execution/evaluation evidence produces explicit descendant workflow or project states.

Real workflows compose motifs. A code-review workflow may contain decomposition, mapped fan-out, verification, conditional redispatch, retry, and effects simultaneously. An evolving research workflow may contain generation, evaluation, selection, recurrence, and longitudinal advancement.

The motif taxonomy should be derived and checked against real systems in the literature rather than presented as a universal ontology. Its contribution is practical vocabulary for describing recurring structures that can be measured and intervened upon.

A second, orthogonal semantic vocabulary may describe **why multiplicity/control exists**—for example decomposition, diversification, verification, refinement, routing, recovery, aggregation, or adaptation. Identical graph shapes can serve different purposes and therefore imply different statistical assumptions. These meanings belong to EAGE/workflow analysis, not GIWRI execution semantics.

### 3.3 Methods: graph interventions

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
- longitudinal descendant comparison.

The paper should not claim invention of each intervention. The contribution is recognizing them as reusable methods applied to a common engineering object under a common evidence discipline.

### 3.4 Practice: evidence-preserving experimental engineering

The recurring methodological loop is:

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

## 5. Evaluation strategy: a 3 x N demonstration

The evaluation should demonstrate two different forms of generality.

### 5.1 Horizontal axis: method diversity on one engineering artifact

Choose one moderately rich reference workflow and apply multiple intervention families to the **same evolving artifact**. The point is not that any individual intervention is novel. The point is that methods currently appearing as separate research studies become a reusable engineering toolbox.

Candidate interventions include:

- edge/node ablation;
- decomposition/repartitioning;
- evaluator replacement or relocation;
- controlled fault injection;
- retry/recovery changes;
- fan-out/resource changes;
- component replacement;
- information-flow changes where representable under initial GIWRI semantics.

An intervention succeeds as a demonstration if it produces an interpretable measurable effect—or a defensible null result—on quality, reliability, cost, latency, traversal, recovery, variance, or another predeclared observable. It does **not** need to produce a novel state-of-the-art optimization result.

Null and negative results are desirable because EAGE is an empirical engineering practice, not a mechanism for post-hoc justification of every structural change.

### 5.2 Vertical axis: workflow diversity

Use at least three structurally different workflows composed from different motif mixtures. A plausible initial set is:

1. **Engineering/review workflow** — hierarchical decomposition + mapped fan-out + verification + conditional recovery;
2. **Generative/problem-solving workflow** — diversification + selection + bounded corrective refinement;
3. **Longitudinal/self-modifying workflow** — evaluation + explicit descendant generation + retained historical evidence + advancement/selection.

The first workflow can receive the deepest intervention campaign. The other two primarily establish representational and methodological breadth, with smaller intervention demonstrations where useful.

This yields the intended 3 x N structure:

```text
                         INTERVENTION METHODS
                 ablate  fault  repartition  retry  replace  ...
                    |      |        |          |       |
Workflow A  ------------------------------------------------
                 deep multi-method experimental campaign

Workflow B  ----------------o-------------------o------------
                 smaller demonstrations

Workflow C  --------o---------------------o------------------
                 smaller demonstrations

        ^
        |
  WORKFLOW / MOTIF DIVERSITY
```

The central empirical question is:

> **Can one generic experimental substrate represent heterogeneous real agentic workflows, apply heterogeneous graph interventions, preserve comparable evidence, and expose measurable consequences without encoding domain semantics?**

---

## 6. Minimum evidentiary bar for a strong EAGE paper

The first paper should not attempt to prove a universal theory of agentic graph design.

A credible initial contribution would establish that meaningful graph-level engineering questions can be operationalized and measured reproducibly.

Candidate experiments include retry-value curves, recurrence diminishing returns, fan-out quality/cost frontiers, evaluator-placement interventions, recovery-path fault campaigns, decomposition/repartitioning, and prior-failure-evidence treatments.

The findings need not be universal and need not all be novel. The publication contribution is the coherent practice and substrate. Individual results should be selected primarily because they exercise distinct intervention methods, motifs, and evidence requirements while producing interpretable measurements.

---

## 7. Reference workloads

The paper should include several workloads rather than rely on one anecdotal agent loop.

The exact suite can evolve, but the first credible set should span different graph motifs and degrees of nondeterminism.

Candidate families include:

1. **Engineering/review specimen**  
   Exercises decomposition, mapped fan-out, validation/verification, partial failures, retry, conditional redispatch, artifact preservation, and effects. A Corpbook-like workflow is a strong candidate because its real implementation has already pressured GIWRI semantics.

2. **Agent generation -> evaluator -> bounded revision specimen**  
   Exercises stochastic execution, recurrence, evaluator placement, prior-failure evidence, and selection.

3. **Longitudinal/self-modifying specimen**  
   Exercises explicit graph/project descendants, evaluation evidence, prompt/config/workflow modification as ordinary project artifacts, and advancement policy. A Praxist/OptiMAS-like structure is a useful representability target without importing their domain-specific semantics into GIWRI.

4. **Deterministic incremental baseline**  
   Establishes clean reuse, invalidation, and causal explanation baselines even if it is not one of the three headline agentic specimens.

Whenever possible, use workloads where outcome evaluation is independently measurable rather than entirely subjective.

---

## 8. Preliminary-results milestone

Before drafting the paper as a result paper rather than a position paper, GIWRI should be able to produce a small but defensible empirical corpus.

A reasonable minimum milestone is:

- at least three structurally distinct workflow specimens spanning multiple graph motifs;
- one reference workflow receiving several distinct intervention families;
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

Roadmap alignment is explicit:

- **Milestone 5** supplies the bounded conditional/recurrent control needed by the paper's reference workflows.
- **Milestone 6** is the research-capable longitudinal boundary: pilot cohorts, treatment comparisons, basic uncertainty, and recomputable experimental reports can begin there.
- **Milestone 7** is the intended publication-readiness tooling boundary because it adds the controlled fault campaigns already present in this minimum evidentiary bar.

This is a sequencing claim about tooling, not a claim that milestone completion automatically produces publishable results. The paper still waits on the actual evidence corpus.

---

## 9. Statistical and experimental posture

The paper should avoid overstating causal claims from observational traces alone.

Use the strongest available design for each question:

- randomized or keyed treatment assignment where practical;
- matched workload cohorts;
- explicit control and treatment graph revisions;
- fixed model/tool/runtime versions where needed;
- repeated stochastic runs with dependence assumptions made explicit;
- uncertainty intervals rather than only point estimates;
- preregistered or at least predeclared primary metrics for substantial experiments;
- explicit separation between exploratory analysis and confirmatory comparison;
- retained treatment provenance sufficient to reproduce cohort construction.

A crucial methodological rule is:

> **Multiplicity is not independence.**

Parallel agents, repeated candidates, retries, evaluators, and repeated runs may share models, prompts, contexts, tools, upstream evidence, or workload characteristics and therefore exhibit correlated failures or outcomes. EAGE should retain joint execution evidence and avoid estimating graph reliability by naïvely multiplying component success probabilities.

The paper should make clear when a conclusion is:

- directly observed;
- estimated statistically;
- simulated/counterfactual;
- causal under an intervention design;
- merely correlated in historical traces.

A core EAGE principle should be:

> **Preserve observations; make the assumptions behind interpretations visible.**

---

## 10. Likely paper contribution structure

A strong first paper could make contributions in five layers.

### Contribution A — EAGE framing

Define **Empirical Agentic Graph Engineering** as the practice of treating structural choices in agentic computation graphs as engineering hypotheses subject to observation, controlled intervention, and longitudinal revision.

### Contribution B — graph-motif vocabulary

Provide a practical, composable vocabulary for recurring computation-graph structures observed across agentic systems. The taxonomy is deliberately non-exhaustive and is offered as engineering language rather than a claim of universal ontology.

### Contribution C — operational evidence model

Describe the minimal distinctions needed to study graphs coherently: semantic activation versus physical attempt; retry versus recurrence; fresh stochastic execution versus exact substitution; authored graph versus runtime expansion versus realized execution; structured result versus execution failure; immutable observations versus derived metrics; and recommendation versus selection authority.

### Contribution D — reusable experimental toolbox

Show that methods currently scattered across bespoke studies—ablation, controlled faults, repartitioning, component replacement, evaluator interventions, resource/fan-out sweeps, and longitudinal comparison—can be applied through one common experimental practice.

### Contribution E — GIWRI and empirical demonstration

Present GIWRI as a reference implementation of the substrate and use the 3 x N evaluation to demonstrate method diversity and workflow/motif diversity. The findings need not be universal or individually novel; they must be measurable, reproducible, and attributable to explicit interventions.

---

## 11. Related-work framing

The related-work section should not argue that nobody has previously performed graph-level agent experiments. The emerging literature increasingly demonstrates the opposite.

The stronger framing is:

> **Researchers are already performing EAGE-like experiments, but largely as bespoke studies implemented independently rather than as instances of a common experimental engineering discipline.**

Recent work on topology interventions, decomposition sweeps, communication structure, fault injection, evaluator/selection changes, workflow-region replacement, historical-execution-guided optimization, and architecture evolution can therefore serve as evidence that the methods recur across research groups and applications.

The background should map prior papers onto two dimensions:

1. **graph motifs / workflow structures studied**, and
2. **experimental interventions or measurements performed**.

This should make visible that apparently separate research contributions repeatedly reconstruct subsets of the same machinery: workflow representation, execution identity, repeated trials, trajectory capture, artifact preservation, intervention machinery, variant identity, outcome collection, and historical comparison.

The novelty claim is not ownership of those individual techniques. It is their synthesis into a coherent discipline and reusable substrate.

Relevant neighboring mature disciplines remain important, including process mining, workflow nets and stochastic Petri nets, reliability engineering, design of experiments, causal inference, queueing networks, discrete-event simulation, fault-tree/event-tree analysis, system identification, and scientific-workflow provenance. EAGE should distinguish its framing from established methods and borrow terminology where appropriate rather than renaming mature concepts unnecessarily.

A defensible contribution statement is:

> **Several mature disciplines and recent agent-system studies already contain pieces of the required methodology; EAGE identifies their common relevance to agentic computation graphs, supplies a compositional structural vocabulary and experimental practice, and operationalizes them in a graph engine designed for nondeterministic agent workflows.**

---

## 12. What the first paper should not claim

Avoid claims that:

- there is one optimal agentic graph topology;
- GIWRI is required for EAGE;
- EAGE invented ablation, fault injection, design of experiments, or other established methods;
- the proposed motif vocabulary is exhaustive or uniquely correct;
- graph metrics alone prove causal responsibility;
- simulator predictions are equivalent to observed runs;
- higher traversal coverage is automatically better;
- more retries, loops, evaluators, or fan-out are inherently wasteful;
- graph simplification is improvement by definition;
- every workflow domain shares the same quality function;
- component or motif behavior transfers across contexts without qualification;
- architecture choices can be optimized without considering workload, model, tool, and resource context.

The first paper should establish a discipline and demonstrate leverage, not prematurely close the research space.

---

## 13. Draft paper outline

This outline is provisional and should evolve around actual evidence rather than forcing experiments into a prewritten narrative.

### 1. Introduction

- Agentic software increasingly exposes system behavior that cannot be inferred reliably from implementation structure alone.
- Recent papers independently perform graph-level interventions and characterization using bespoke machinery.
- Mature engineering depends on both artifact-specific testing and accumulated reusable characterization.
- Define EAGE.
- State contributions: framing, motif vocabulary, evidence model/methods, GIWRI, and multi-workflow/multi-intervention evaluation.

### 2. Background and motivating prior work

- Agentic workflows as computation graphs.
- Examples of one-off topology, decomposition, fault, evaluator, retry/recovery, and workflow-evolution studies.
- Cross-domain methodological antecedents.
- Gap: fragmented experimental infrastructure and terminology rather than absence of experiments.

### 3. Agentic computation graph motifs

- Define motif versus workflow class.
- Present the initial motif taxonomy with small graph diagrams.
- Show composition of motifs in representative real workflows.
- Separate structural shape from semantic purpose of multiplicity/control.

### 4. Empirical Agentic Graph Engineering

- Object of study.
- Intervention families.
- Controls/treatments and graph revision identity.
- Authored structure versus realized execution.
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
- Explicitly state what GIWRI does not semantically know.

### 6. Experimental design

- Introduce the 3 x N matrix.
- Three workflow specimens and their motif compositions.
- Deep intervention campaign on the primary specimen.
- Smaller cross-workflow interventions.
- Outcome metrics, cohorts, controls, treatment assignment, and uncertainty.

### 7. Results

- Intervention effects on the primary workflow.
- Cross-workflow representability and intervention results.
- At least one null/negative intervention.
- Cost/reliability/quality/traversal tradeoffs rather than optimization-only reporting.
- Demonstrate recomputation from retained evidence.

### 8. Discussion

- What becomes routine engineering rather than one-off research.
- Limits of transfer across models/workloads.
- Toward accumulated component and motif characterization.
- What EAGE does and does not standardize.
- Threats to validity.

### 9. Related work

- Organize by motifs and experimental methods where possible rather than chronology alone.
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

Implement conditional routing/recovery and bounded revenance so the reference suite can represent evaluator-driven correction, recovery paths, and recurrence-budget interventions rather than restricting the paper to DAG-shaped specimens.

### Step 3 — land Milestone 6 longitudinal analysis and run pilot cohorts

Build the analysis path from authoritative GIWRI evidence to versioned cohorts, treatments, metrics, uncertainty estimates, and longitudinal comparisons. Implement the initial reference workflows and use small cohorts to validate instrumentation, dependence assumptions, treatment assignment, failure classification, and the practical 3 x N design.

### Step 4 — formalize the motif/intervention taxonomy against the literature corpus

In parallel with implementation and pilots, code existing and newly surfaced agentic systems by recurring structural motifs and experimental intervention families. Revise the vocabulary when real systems expose missing distinctions rather than forcing examples into the initial taxonomy.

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
8. The literature review has mapped recurring motifs and intervention methods and narrowed novelty claims accordingly.
9. The paper can describe GIWRI as an **actual operational tool**, not merely a planned architecture.

The strategic principle is straightforward:

> **EAGE is much stronger when the paper can point to a working system and say: this is how we actually study the graph.**
