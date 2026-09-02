# EAGE taxonomy and literature matrix

**Status:** working research taxonomy and literature-coding artifact  
**Scope:** recurring structures, control mechanisms, semantic purposes, and empirical intervention methods in agentic computation graphs; coding of adjacent literature used to pressure-test the EAGE vocabulary

This document is deliberately separate from the EAGE paper plan. Its purpose is to let the taxonomy change under contact with real systems without repeatedly rewriting the paper narrative.

The central hypothesis is not that EAGE invents the individual structures or experimental methods below. It is that recent agent-system research repeatedly reconstructs subsets of a common engineering vocabulary and toolbox.

> **In an immature engineering domain, ordinary engineering questions become research papers.**

The matrix should make that claim inspectable rather than rhetorical.

---

## 1. Coding principles

1. **Motifs are composable, not mutually exclusive workflow classes.** A real workflow may contain decomposition, fan-out, verification, selection, recurrence, and recovery simultaneously.
2. **Structure and purpose are distinct.** The same fan-out shape can implement decomposition, diversification, verification, redundancy, or load partitioning.
3. **Runtime realization is distinct from authored structure.** Conditional routing, dynamic expansion, and runtime topology adaptation describe how a graph is realized, not necessarily a static local motif.
4. **Longitudinal evolution is distinct from within-run control.** A workflow that produces and evaluates descendant workflow/project states operates across graph revisions.
5. **Intervention methods are not motifs.** Ablation, fault injection, replacement, and repartitioning are ways of experimentally challenging an engineering artifact.
6. **Analysis methods are not interventions.** Traversal reconstruction or failure attribution may consume retained evidence without changing the treatment graph.
7. **No category is presumed exhaustive or novel.** Categories should be retained only when they distinguish recurring engineering questions in actual systems.
8. **GIWRI remains semantically generic.** These are EAGE analysis terms, not kernel node types.

---

## 2. Structural motif taxonomy

| Motif | Structural signature | Common engineering question |
|---|---|---|
| **Pipeline** | staged A -> B -> C transformation | Which stage contributes cost, quality, latency, or failure? |
| **Fan-out / gather** | one state produces multiple child computations that later collect | How much multiplicity is useful, and how should partial completion behave? |
| **Hierarchical decomposition** | planner/parent partitions a problem into subordinate work | Is the partition appropriate, and at what granularity? |
| **Diversification / selection** | multiple alternative candidates followed by choice | Does candidate diversity improve the selected result enough to justify cost? |
| **Verification** | one or more computations challenge an upstream claim/artifact | Does verification detect meaningful failures, and where should it occur? |
| **Corrective recurrence / refinement** | an evaluation routes work through bounded semantic revision | When do additional revisions stop paying for themselves? |
| **Redundant replication** | multiple computations intentionally attempt equivalent work | Does redundancy improve reliability given correlated failure? |
| **Merge / synthesis** | multiple heterogeneous results are combined into a new artifact | Which inputs contribute, conflict, or introduce failure? |
| **Shared-artifact / stigmergic coordination** | later computation observes persistent artifacts/environment modified by earlier computation | What coordination occurs through state even without direct messaging? |
| **Peer communication cohort** | concurrently active agents exchange messages over a declared communication topology | Which communication edges, directionality, or payloads contribute? |

`Peer communication cohort` is useful EAGE vocabulary even though direct inter-Activation communication is outside initial GIWRI scope.

---

## 3. Control and graph-realization mechanisms

These describe how authored possibilities become realized execution structure.

| Mechanism | Description | Distinguishing question |
|---|---|---|
| **Conditional routing** | observed state chooses among declared downstream paths | Is the routing condition/policy selecting useful computation? |
| **Recovery routing** | failure or degraded outcome selects a remediation path | Does recovery improve terminal outcomes relative to fail/redo? |
| **Retry** | another physical attempt is made for the same semantic activation | What retry budget/policy is justified? |
| **Mapped expansion** | finite runtime collection determines multiplicity at a declared expansion site | How do cardinality, per-item outcomes, and scheduling interact? |
| **Supervisor steering** | a supervisory process redirects, interrupts, or constrains active subordinate work | Does live intervention outperform post-hoc recurrence or restart? |
| **Runtime adaptive routing** | model/component/path choice changes during execution based on observed progress/state | When does adaptive routing justify its decision overhead/complexity? |
| **Runtime topology adaptation** | graph connectivity or local architecture itself changes during execution | Which topology changes help, under what evidence and cost threshold? |
| **Budget termination** | recurrence/fan-out/exploration stops under explicit cost/time/attempt limits | Where is the useful operating envelope? |

---

## 4. Longitudinal mechanisms

These operate across executions, workflow revisions, or project descendants.

| Mechanism | Description | Engineering question |
|---|---|---|
| **Descendant generation** | execution produces a proposed new workflow/project/configuration state | What changed, and why was that descendant generated? |
| **Evaluation / qualification** | descendant is tested against explicit evidence or held-out work | Does the descendant improve the intended properties? |
| **Promotion / gating** | evidence controls whether a descendant becomes the selected state | What evidence is sufficient to advance or reject a change? |
| **Historical evidence reuse** | prior execution evidence informs later design/execution | Which evidence transfers to the current context? |
| **Experience distillation** | executions are transformed into reusable skills, rules, memories, or knowledge | What information survives distillation and what is lost? |
| **Architecture evolution** | graph/harness structure changes over successive generations | Which structural changes persist, regress, or interact over lineage? |

---

## 5. Semantic purposes of multiplicity and control

This vocabulary is orthogonal to graph shape.

- **decomposition** — divide a problem into distinct subproblems;
- **diversification** — obtain alternative solutions or reasoning paths;
- **verification** — independently challenge a result;
- **redundancy** — tolerate stochastic/component failure;
- **aggregation** — combine partial evidence/results;
- **selection** — choose among alternatives;
- **refinement** — improve an existing artifact iteratively;
- **routing** — choose computation based on observed state;
- **recovery** — restore progress after failure/degradation;
- **adaptation** — change future computation using accumulated evidence;
- **coordination** — exchange information or modify shared state to influence peers;
- **load partitioning** — distribute work for throughput/resource reasons.

Identical topology does not imply identical statistical interpretation. Three parallel agents solving the same problem for diversity are not equivalent to three agents verifying the same claim or processing independent shards.

---

## 6. EAGE empirical-method taxonomy

### 6.1 Controlled interventions

| Method | Treatment variable | Typical question |
|---|---|---|
| **Node ablation** | remove/bypass component | Does this component contribute? |
| **Edge ablation** | remove information/dependency path | Does this dependency or communication path contribute? |
| **Component substitution** | replace node implementation/model/prompt/tool | Which implementation is preferable under matched context? |
| **Repartitioning / decomposition sweep** | change boundaries or number of subproblems/workers | Is the decomposition well chosen? |
| **Topology intervention** | alter graph connectivity | Which coordination structure works best under this workload? |
| **Information-flow intervention** | alter visibility, payload, compression, timing, or direction | What information actually needs to cross this edge? |
| **Evaluator intervention** | insert/remove/replace/relocate evaluator or selector | Is evaluation helping, and where? |
| **Controlled fault injection** | introduce known failure/degradation | Does the graph detect, contain, and recover from faults? |
| **Retry/recovery intervention** | alter attempt/recovery policy | Which response to failure is justified? |
| **Recurrence-budget sweep** | alter maximum revisions/loops | Where do returns diminish? |
| **Fan-out/resource sweep** | alter multiplicity/concurrency/budget | What quality/reliability/cost frontier results? |
| **Runtime-policy comparison** | replace adaptive routing/steering policy | Does adaptation outperform a simpler fixed policy? |
| **Fixed-evidence replay** | hold upstream evidence constant while varying downstream logic | Which downstream component caused the observed delta? |
| **Promotion/gating intervention** | alter evidence threshold or descendant-selection rule | Which advancement policy avoids regressions while permitting improvement? |
| **Cross-lineage descendant comparison** | compare explicit historical descendants | Which changes survive repeated workloads and contexts? |

### 6.2 Observational / analytical methods

| Method | Evidence consumed | Typical question |
|---|---|---|
| **Traversal reconstruction** | execution events/trajectories | What graph did the system actually execute? |
| **Behavioral topology inference** | populations of traces | What recurring state/transition structure emerges across runs? |
| **Failure attribution** | dependency/influence/trace graph | Where did a terminal failure originate? |
| **Artifact/evidence provenance analysis** | artifact lineage and typed relations | Which observations support a claim or outcome? |
| **Cost/resource characterization** | timing, tokens, compute, network, storage | What systems behavior does this graph induce? |
| **Dependence analysis** | joint outcomes across agents/attempts | Are apparent redundant observations actually independent? |
| **Longitudinal utility analysis** | repeated descendants and later outcomes | Did a retained component/skill/change remain useful over time? |

---

## 7. Literature-to-toolbox matrix

This is a working coding table, not a final bibliography. Entries should be checked against primary papers before publication. `X` means the method is central or explicit; `~` means it is materially present but secondary.

| Work | Ablation | Faults | Repartition | Topology / info flow | Evaluator / selection | Runtime policy | Traversal / attribution | Longitudinal evolution |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **E2-Explainer** | X |  |  | X |  |  | ~ |  |
| **AgentChaos / AGENTCHAOSBENCH** |  | X |  |  |  |  | ~ |  |
| **llmmas-otel** |  | X |  |  |  |  | X |  |
| **VAT decomposition sweep** |  | ~ | X | ~ |  |  |  |  |
| **Interaction Tax** | ~ |  |  | X |  |  |  |  |
| **Traffic Modelling of MAS topology** |  |  |  | X |  |  | X |  |
| **ACES** | X |  |  |  | ~ |  |  |  |
| **Candidate supply / answer selection** |  |  |  |  |  | X |  | ~ |  |
| **Agent Behavioral Contracts II** |  |  |  | ~ |  |  | X |  |
| **GRAFT** |  |  |  | X |  | X |  | ~ |
| **ProgRouter** |  |  |  | ~ |  | X |  |  |
| **K-GAT** |  |  |  | X |  | X |  |  |
| **Eureka** |  |  | X | X | ~ | X | ~ | X |
| **PILOT in the Loop** |  |  |  | ~ | ~ | X | X | X |
| **Graphectory** |  |  |  |  |  | ~ | X |  |
| **Automata from Agent Traces** |  |  |  |  |  |  | X | ~ |
| **Adaptive Influence Graphs** |  |  |  |  |  |  | X |  |
| **LEDGER** |  |  |  |  |  |  | X | ~ |
| **Praxist** |  |  |  |  | X |  | X | X |
| **FlowScout** |  |  |  | X |  | X | ~ | X |
| **FlowEvo** | ~ |  |  | ~ | X |  | ~ | X |
| **WikiSkill** |  |  |  |  | ~ |  | ~ | X |
| **OptiMAS** |  |  |  | X | ~ | X | ~ | X |
| **StarHarness** | ~ |  |  | X | X | X | X | X |
| **HarnessEvolve** | ~ |  |  | ~ | X | X | X | X |
| **JIT-Agent** |  |  |  | X | ~ | X | ~ | X |
| **Harness-of-Harness** |  |  |  | ~ | X | ~ | ~ | X |
| **DS-Lighting** | X |  | ~ | ~ | X |  | ~ |  |

The expected paper-level observation is not that every cell is occupied. It is that research groups repeatedly construct overlapping subsets of the same experimental apparatus for questions that an engineer may want to ask of one actual artifact.

---

## 8. Literature-to-structure matrix

This table pressures the graph vocabulary rather than the intervention vocabulary.

| Work / system | Pipeline | Fan-out / gather | Decomposition | Diversify / select | Verify | Recurrence | Adaptive control | Longitudinal evolution | Shared-state / communication |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **Thinkingbox workflows** | X | ~ | ~ |  | X | ~ | ~ |  | X |
| **VAT decomposition sweep** | X | X | X |  | ~ |  |  |  |  |
| **Interaction Tax** |  | X |  | X |  |  | ~ |  | X |
| **Traffic Modelling MAS** | ~ | X |  |  |  |  | ~ |  | X |
| **GRAFT** | X | ~ | ~ |  | ~ | ~ | X | ~ |  |
| **Eureka** | X | X | X | ~ | X | X | X | X | ~ |
| **PILOT in the Loop** | X |  |  |  | X | X | X | X | ~ |
| **ProgRouter** | X |  |  |  |  |  | X |  |  |
| **K-GAT** | ~ | X |  | ~ | X |  | X |  | X |
| **SwarmWorld** |  | ~ |  |  |  | X | X | X | X |
| **Praxist** | X | X | X | X | X | X | ~ | X | X |
| **FlowScout** | X | X | ~ | X | ~ |  | X | X |  |
| **FlowEvo** | X | ~ | ~ | ~ | X | X | ~ | X |  |
| **OptiMAS** | X | X | X | ~ | X | X | X | X | X |
| **StarHarness** | X | X | X | X | X | X | X | X | ~ |
| **HarnessEvolve** | X | ~ | ~ |  | X | X | X | X |  |
| **Harness-of-Harness** | X | ~ | X | ~ | X | X | ~ | X |  |
| **Artic** | X | ~ | ~ |  | X | X | X |  | X |

This table should eventually code concrete graph fragments rather than infer structure only from high-level paper descriptions.

---

## 9. Ordinary engineering questions represented as research contributions

This table is intended to support the EAGE motivation directly.

| Ordinary engineering question | Example recent research manifestation |
|---|---|
| Does this component contribute? | ACES; E2-Explainer; ablation studies |
| Is this decomposition appropriate? | VAT controlled decomposition sweep |
| What happens when this component fails? | AgentChaos; AGENTCHAOSBENCH; llmmas-otel |
| Does redundancy actually improve reliability? | Agent Behavioral Contracts II |
| Is this communication structure useful? | E2-Explainer; Interaction Tax; Traffic Modelling; K-GAT |
| What information needs to cross this boundary? | Constraint Weakening; Interaction Tax; E2-Explainer |
| Is this evaluator/selector helping? | Candidate supply and answer selection; ACES |
| Is this recovery/adaptation policy effective? | GRAFT; PILOT; ProgRouter; Eureka |
| What does the system actually do in operation? | Graphectory; Automata from Agent Traces; LEDGER |
| Which component caused the failure? | Adaptive Influence Graphs and related failure-attribution work |
| Should this revision replace the previous one? | HarnessEvolve; StarHarness; OptiMAS |
| Can prior executions improve later designs? | Praxist; FlowScout; FlowEvo; WikiSkill; HarnessEvolve |
| Does graph structure alter infrastructure behavior? | Traffic Modelling of Multi-Agent Systems |

Two framing observations follow:

> **The proliferation of one-off agent architecture experiments is not evidence that the engineering problem has been solved; it is evidence that the experimental apparatus has not yet become infrastructure.**

> **EAGE asks what happens when methods currently distributed across separate research papers are placed on the same engineer's workbench.**

---

## 10. Taxonomy pressure tests and open questions

The literature coding should explicitly test these questions rather than assume the initial categories survive:

- Is **supervisor steering** sufficiently recurrent and structurally distinct to deserve its own control mechanism?
- Should **verification** be a structural motif, semantic purpose, or both depending on representation?
- Is **selection** best represented as part of diversification/selection or as a generic control operation applicable to heterogeneous predecessors?
- When does **shared-artifact coordination** become meaningfully different from ordinary artifact dependency?
- How should EAGE describe direct communicating cohorts without making communication a prerequisite for agentic computation graphs?
- Should **runtime topology adaptation** and **runtime routing** remain separate categories?
- Which longitudinal mechanisms are truly graph-specific versus generic experiment/version-management concepts?
- Can the same intervention vocabulary describe deterministic scientific workflows, agentic coding systems, and open-ended research agents without semantic stretching?
- Which methods require causal treatment assignment, and which are properly observational analyses?
- Which metrics can transfer across workflow families, and which must remain domain-specific?

---

## 11. Planned use in the EAGE paper

This working artifact should feed at least three paper elements:

1. **Motif figure:** a compact visual vocabulary of recurring structural motifs, explicitly composable and non-exhaustive.
2. **Prior-work/toolbox matrix:** evidence that apparently separate papers repeatedly instantiate common intervention and analysis methods.
3. **3 x N evaluation design:** choose three reference workflows spanning different motif/control mixtures, then apply multiple literature-grounded EAGE interventions to one primary engineering artifact and smaller demonstrations to the others.

The final paper should cite primary sources for every coded paper and should not rely on this working matrix as authority. Before publication, each row should be checked against the latest paper version and tagged with exact evidence for each assigned category.

The intended disciplinary claim remains:

> **Researchers keep independently rebuilding pieces of an engineering toolbox that does not yet exist as a coherent discipline and substrate. EAGE names and organizes that toolbox; GIWRI demonstrates that substantial parts of it can be operationalized generically.**
