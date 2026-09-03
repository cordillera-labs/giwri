# EAGE taxonomy and literature matrix

**Status:** working research taxonomy, reference-audit ledger, and literature-coding artifact  
**Scope:** recurring structures, control mechanisms, semantic purposes, and empirical intervention methods in agentic computation graphs; coding of adjacent literature used to pressure-test the EAGE vocabulary  
**Reference audit:** reconciled 2026-09-02 against `empirical-agentic-graph-engineering.md`, `empirical-graph-literature-review-agenda.md`, `eage-paper-and-preliminary-results-plan.md`, and the accumulated EAGE literature-watch corpus.

This document is deliberately separate from the EAGE paper plan. Its purpose is to let the taxonomy change under contact with real systems without repeatedly rewriting the paper narrative, and to prevent references from disappearing as the literature corpus grows.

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
9. **The reference ledger is broader than the paper's eventual citation set.** A work can be retained as an antecedent, negative boundary case, or taxonomy pressure test without appearing in the final paper.
10. **Unverified coding remains visibly provisional.** Inclusion in the ledger does not imply that every matrix mark has been rechecked against the latest primary-source version.

---

## 2. Reference-audit ledger

This ledger is the canonical inventory for EAGE taxonomy work. It distinguishes concrete works from broad literature families and records why a reference is being retained. The audit is about corpus completeness; primary-source evidence for individual matrix cells remains a separate publication-readiness task.

### 2.1 Agentic graph, harness, orchestration, and trace corpus

| Work | EAGE relevance | Current disposition |
|---|---|---|
| **Graph Engineering in the Era of LLM Agents: From Individual Intelligence to System Intelligence** | Explicitly names graph engineering as an emerging system-design layer; important positioning neighbor | positioning / related work |
| **E2-Explainer** | Edge-level causal/communication interventions and critical-subgraph extraction | toolbox + topology |
| **AgentChaos** | Controlled runtime fault injection in agent systems | toolbox: fault injection |
| **AGENTCHAOSBENCH** | Paired faulty/control traces across fault classes and applications | toolbox: faults + diagnosis |
| **Observability and Fault Injection for LLM-Based Multi-Agent Systems in Software Engineering (`llmmas-otel`)** | Trace instrumentation plus targeted fault injection | toolbox: instrumentation + faults |
| **Right-Sizing LLM-Agent Decomposition in VAT Determination** | Controlled 1–5 worker partition sweep with repeated trials and matched-token controls | toolbox: repartitioning |
| **The Interaction Tax** | Controlled information-sharing intervention; communication can erase useful diversity | topology / information flow |
| **Towards Traffic Modelling of Multi-Agent Systems: The Role of Coordination Topology** | Holds application fixed while varying topology and measuring systems/network consequences | topology + resource characterization |
| **Agent Behavioral Contracts II: Certifying Compositional Reliability Without Assuming Independence** | Direct evidence that redundant agents can fail dependently | dependence / reliability |
| **ACES** | Paired component-present/component-absent trials and measured lift | toolbox: component intervention |
| **Candidate supply and answer selection shape the value of LLM judging** | Fixed upstream candidate pools with downstream selection intervention | evaluator / fixed-evidence replay |
| **GRAFT: Global Optimization and Inference-Time Region Grafting for Agentic Workflows** | Replaces local workflow regions while preserving global workflow consistency | topology / region intervention |
| **ProgRouter: Online Progress-Guided Orchestration for Multi-Agent LLM Workflows under Quality-Cost Tradeoffs** | Runtime routing from observed progress state | adaptive control |
| **When Evidence Shapes Collaboration: Knowledge-Conditioned Topology Generation for Multi-Agent Systems (K-GAT)** | Evidence-conditioned collaboration topology generation | topology adaptation |
| **RGA-Designer** | Reward-guided multi-agent communication-topology generation | topology optimization |
| **Eureka: Task-Conditioned Meta-Agent Orchestration for Scientific Discovery** | Dynamic obligation graphs, local topology formation, and architecture evolution | adaptive topology + longitudinal evolution |
| **PILOT in the Loop: Live Self-Improvement for Long-Horizon Agents** | Supervisor can redirect/abort live execution and distill experience into later behavior | supervisor steering + longitudinal adaptation |
| **Thinkingbox: One Success Isn't Reliability...** | Repeated stateful workflow executions with full traces and terminal-state checking | repeated execution / reliability |
| **Graphectory / Graphectory Viewer** | Realized trajectory graphs and success/failure comparison | traversal analysis |
| **Automata from Agent Traces: Failure and Next-Step Prediction** | Collapses populations of traces into behavioral state-transition models | behavioral topology inference |
| **Adaptive Influence Graphs for Failure Attribution in Multi-Agent Systems** | Influence/dependency graph traversal for failure localization | failure attribution |
| **LEDGER: Claim-to-Evidence Trace Graphs for Auditing LLM Agents** | Layered evidence/trace graph separating observations and interpreted relations | provenance / auditability |
| **Evidence-Calibrated Runtime Reconstruction for Agent Skills Across Heterogeneous Coding Agents** | Separates immutable events, deterministic relations, inferred diagnoses, and controlled outcomes | evidence model / reconstruction |
| **Parsing the Stream: A Live Trace Model for Long-Horizon Agents and Their Observers** | Append-only event ledger folded into typed run state and observer views | evidence model / trace instrumentation |
| **Architectural Implications of Agentic AI Workflows** | Empirically links workflow structure to resource demand and critical paths | systems characterization |
| **Constraint Weakening in LLM Agent Workflows** | Shows that handoff representation can weaken operational constraints across edges | information-flow semantics |
| **Natural-Language Workflows Are Not Software Yet: Artifact-Driven Compilation for Reliable Agent Execution (Artic)** | Explicit artifact reads/writes, branches/loops, static analysis, and dry-run structural refinement | workflow representation / structure |
| **DS-Lighting: Making Agent Harnesses Explicit for Data-Science Automation** | Explicit harness layers and controlled comparisons/ablations | harness representation + ablation |
| **JIT-Agent: Scaling Harness Intelligence via Just-in-Time Harness Evolution** | Machine-generated, repaired, archived harness configurations | harness evolution |
| **StarHarness: Evolving Harnesses with Stratified Search for Enterprise Environments** | Evolves prompts/tools/subagents/loops/state with hidden selection and held-out evaluation | longitudinal harness engineering |
| **HarnessEvolve: Learning from Reference Trajectories for Reliable Agent Self-Evolution** | Reference-trajectory diagnosis, gated harness updates, held-out validation | longitudinal promotion / gating |
| **Harness-of-Harness: Multi-Day Autonomous Software Development with Continual Improvement** | Repeated autonomous improvement cycles with versioned project history and evaluation | longitudinal workflow/project evolution |
| **OptiMAS: Automatically Optimize Multi-Agent System** | Uses trajectories and task feedback to modify MAS prompts/configuration/architecture across revisions | longitudinal architecture optimization |
| **FlowScout** | Mines historical executions into a coordination graph and refines topology via search | history-guided topology evolution |
| **FlowEvo** | Compiles successful workflows into persistent skills and tracks downstream utility/negative transfer | experience distillation + longitudinal utility |
| **WikiSkill: Compiling Agent Experience into Persistent Knowledge for Skill Evolution** | Separates raw experience, accumulated knowledge, and executable skills | cumulative engineering knowledge |
| **Praxist: From Experimental Artifacts to Solution Lineages** | Typed evidence graph, findings, evaluation, solution lineages, and generational research evolution | longitudinal evidence / lineage |
| **Beyond Scaling / Experience Graph Memory** | Persistent experience graph supporting accumulated optimization knowledge | longitudinal evidence / memory |
| **SwarmWorld: Stigmergic technological evolution in societies of language-model agents** | Coordination through persistent shared artifacts/environment rather than only messages | shared-artifact coordination |
| **Form Without Function: Agent Social Behavior in the Moltbook Network** | Shows sparse reciprocity and shallow realized conversation despite apparent social graph | realized communication topology; secondary |
| **Structural Divergence Between AI-Agent and Human Social Networks in Moltbook** | Heavy-tailed asymmetric connectivity and low reciprocity | realized communication topology; secondary |
| **Learning to Evaluate Before Improving** | Evaluation-first workflow design; relevant to evaluator placement but narrower than core EAGE | adjacent / secondary |

### 2.2 Mature cross-domain seed references already present in the background agenda

These references should not be forced into the agentic motif matrix. They are retained because they supply mature methods or analogues for questions EAGE is trying to make routine.

| Work / literature seed | Domain | EAGE question it informs | Coding status |
|---|---|---|---|
| **Product lifecycle-oriented quality and productivity improvement based on stream of variation methodology** (Computers in Industry, 2007; DOI `10.1016/j.compind.2007.06.023`) | multistage manufacturing | propagation of variation/quality through stages | background antecedent; detailed coding pending |
| **Allocation of quality control stations in multistage manufacturing systems** (Computers & Industrial Engineering, 2011; DOI `10.1016/j.cie.2010.12.022`) | manufacturing quality engineering | evaluator/inspection placement under cost trade-offs | background antecedent; detailed coding pending |
| **Markov modeling and analysis of multi-stage manufacturing systems with remote quality information feedback** (Computers & Industrial Engineering, 2015; DOI `10.1016/j.cie.2015.06.012`) | multistage manufacturing | feedback, quality propagation, system-level outcomes | background antecedent; detailed coding pending |
| **A methodology for data-driven adjustment of variation propagation models in multistage manufacturing processes** (Journal of Manufacturing Systems, 2023; DOI `10.1016/j.jmsy.2023.02.005`) | manufacturing systems | calibrating process models from observed evidence | background antecedent; detailed coding pending |
| **Stochastic deep Koopman model for quality propagation analysis in multistage manufacturing systems** (Journal of Manufacturing Systems, 2023; DOI `10.1016/j.jmsy.2023.10.012`) | manufacturing systems | stochastic propagation and predictive process modeling | background antecedent; detailed coding pending |
| **Soundness of workflow nets: classification, decidability, and analysis** (Formal Aspects of Computing, 2011) | workflow nets / Petri nets | formal properties of workflow structure | background antecedent; detailed coding pending |

The background agenda additionally names literature families rather than single citations: Shi/Stream-of-Variation work; Abellán-Nebot/Liu/Subirón variation-source and calibration work; workflow nets and stochastic Petri nets; process mining; predictive process monitoring; event-log-driven business-process simulation; scientific-workflow provenance; reliability engineering; process systems engineering and fault diagnosis; operations research and queueing; design of experiments and causal inference; discrete-event simulation; system identification; HAZOP/FMEA; fault-tree/event-tree analysis; Zero Defect Manufacturing; and virtual metrology. These remain **search families**, not silently converted into pseudo-citations.

The literature agenda also names Airflow, Temporal, LangGraph, Snakemake, and Nextflow as workflow-system examples. They are comparison systems, not paper references, and therefore are intentionally not given rows in the paper ledger unless a specific scholarly work about them becomes relevant.

### 2.3 Audit reconciliation result

The 2026-09-02 audit found that the first version of this matrix was **not** a complete superset of the existing EAGE/background corpus. In particular it omitted the mature manufacturing/workflow-net seed papers and several agentic papers that had surfaced after or outside the original matrix construction. Those references are now retained explicitly above.

The audit also corrected several bookkeeping problems:

- **AgentChaos** and **AGENTCHAOSBENCH** are retained as separate works rather than one combined pseudo-reference.
- shorthand labels such as **VAT decomposition sweep**, **Traffic Modelling MAS**, **Candidate supply / answer selection**, **Adaptive Influence Graphs**, and **Artic** are mapped to canonical titles in this ledger;
- **Constraint Weakening** was already used in the engineering-question table but had no main matrix row;
- **Thinkingbox** appeared only in the structure matrix;
- newer evidence-model, graph-engineering, topology-generation, and longitudinal-harness papers were absent from the first matrix;
- cross-domain antecedents remain in a separate background ledger instead of being misclassified as agentic graph motifs.

---

## 3. Structural motif taxonomy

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

## 4. Control and graph-realization mechanisms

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

## 5. Longitudinal mechanisms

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

## 6. Semantic purposes of multiplicity and control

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

## 7. EAGE empirical-method taxonomy

### 7.1 Controlled interventions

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

### 7.2 Observational / analytical methods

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

## 8. Literature-to-toolbox matrix

This is a working coding table, not a final bibliography. Entries should be checked against primary papers before publication. `X` means the method is central or explicit; `~` means it is materially present but secondary. Ledger-only works remain uncoded here until their treatment variables are checked against the primary source.

| Work | Ablation | Faults | Repartition | Topology / info flow | Evaluator / selection | Runtime policy | Traversal / attribution | Longitudinal evolution |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **E2-Explainer** | X |  |  | X |  |  | ~ |  |
| **AgentChaos** |  | X |  |  |  |  | ~ |  |
| **AGENTCHAOSBENCH** |  | X |  |  |  |  | X |  |
| **llmmas-otel** |  | X |  |  |  |  | X |  |
| **Right-Sizing LLM-Agent Decomposition in VAT Determination** |  | ~ | X | ~ |  |  |  |  |
| **The Interaction Tax** | ~ |  |  | X |  |  |  |  |
| **Towards Traffic Modelling of Multi-Agent Systems** |  |  |  | X |  |  | X |  |
| **ACES** | X |  |  |  | ~ |  |  |  |
| **Candidate supply and answer selection** |  |  |  |  | X |  | ~ |  |
| **Agent Behavioral Contracts II** |  |  |  | ~ |  |  | X |  |
| **GRAFT** |  |  |  | X |  | X |  | ~ |
| **ProgRouter** |  |  |  | ~ |  | X |  |  |
| **K-GAT** |  |  |  | X |  | X |  |  |
| **RGA-Designer** |  |  |  | X |  | X |  | ~ |
| **Eureka** |  |  | X | X | ~ | X | ~ | X |
| **PILOT in the Loop** |  |  |  | ~ | ~ | X | X | X |
| **Thinkingbox** |  |  |  |  | ~ |  | X |  |
| **Graphectory** |  |  |  |  |  | ~ | X |  |
| **Automata from Agent Traces** |  |  |  |  |  |  | X | ~ |
| **Adaptive Influence Graphs** |  |  |  |  |  |  | X |  |
| **LEDGER** |  |  |  |  |  |  | X | ~ |
| **Evidence-Calibrated Runtime Reconstruction** |  | X |  |  |  |  | X | ~ |
| **Parsing the Stream** |  |  |  |  |  |  | X | ~ |
| **Architectural Implications of Agentic AI Workflows** |  |  |  | ~ |  |  | X |  |
| **Constraint Weakening in LLM Agent Workflows** | ~ |  |  | X |  |  | ~ |  |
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

## 9. Literature-to-structure matrix

This table pressures the graph vocabulary rather than the intervention vocabulary.

| Work / system | Pipeline | Fan-out / gather | Decomposition | Diversify / select | Verify | Recurrence | Adaptive control | Longitudinal evolution | Shared-state / communication |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **Thinkingbox workflows** | X | ~ | ~ |  | X | ~ | ~ |  | X |
| **Right-Sizing LLM-Agent Decomposition in VAT Determination** | X | X | X |  | ~ |  |  |  |  |
| **The Interaction Tax** |  | X |  | X |  |  | ~ |  | X |
| **Towards Traffic Modelling of Multi-Agent Systems** | ~ | X |  |  |  |  | ~ |  | X |
| **GRAFT** | X | ~ | ~ |  | ~ | ~ | X | ~ |  |
| **Eureka** | X | X | X | ~ | X | X | X | X | ~ |
| **PILOT in the Loop** | X |  |  |  | X | X | X | X | ~ |
| **ProgRouter** | X |  |  |  |  |  | X |  |  |
| **K-GAT** | ~ | X |  | ~ | X |  | X |  | X |
| **RGA-Designer** | ~ | X |  | ~ | ~ |  | X | ~ | X |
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

## 10. Ordinary engineering questions represented as research contributions

This table is intended to support the EAGE motivation directly.

| Ordinary engineering question | Example recent research manifestation |
|---|---|
| Does this component contribute? | ACES; E2-Explainer; ablation studies |
| Is this decomposition appropriate? | Right-Sizing LLM-Agent Decomposition in VAT Determination |
| What happens when this component fails? | AgentChaos; AGENTCHAOSBENCH; llmmas-otel |
| Does redundancy actually improve reliability? | Agent Behavioral Contracts II |
| Is this communication structure useful? | E2-Explainer; Interaction Tax; Traffic Modelling; K-GAT; RGA-Designer |
| What information needs to cross this boundary? | Constraint Weakening; Interaction Tax; E2-Explainer |
| Is this evaluator/selector helping? | Candidate supply and answer selection; ACES |
| Where should an evaluator/inspection point go? | candidate-selection studies; Allocation of quality control stations in multistage manufacturing systems |
| Is this recovery/adaptation policy effective? | GRAFT; PILOT; ProgRouter; Eureka |
| What does the system actually do in operation? | Graphectory; Automata from Agent Traces; LEDGER; Parsing the Stream |
| Which component caused the failure? | Adaptive Influence Graphs; manufacturing variation-source identification; process FDD |
| Should this revision replace the previous one? | HarnessEvolve; StarHarness; OptiMAS |
| Can prior executions improve later designs? | Praxist; FlowScout; FlowEvo; WikiSkill; HarnessEvolve |
| Does graph structure alter infrastructure behavior? | Traffic Modelling; Architectural Implications of Agentic AI Workflows |
| How does quality/failure propagate through stages? | Stream-of-Variation and multistage-manufacturing quality-propagation literature |
| Can a process model be calibrated from historical traces? | data-driven variation-propagation calibration; process mining; Automata from Agent Traces |

Two framing observations follow:

> **The proliferation of one-off agent architecture experiments is not evidence that the engineering problem has been solved; it is evidence that the experimental apparatus has not yet become infrastructure.**

> **EAGE asks what happens when methods currently distributed across separate research papers are placed on the same engineer's workbench.**

---

## 11. Taxonomy pressure tests and open questions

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
- Which mature process/reliability concepts should be adopted directly rather than renamed into EAGE-specific terminology?
- Does the taxonomy need an explicit category for **inspection/evaluator placement**, or is evaluator intervention sufficient as a method over verification motifs?

---

## 12. Publication-readiness audit procedure

Before the EAGE paper freezes its related-work taxonomy, each candidate citation should pass the following audit:

1. resolve the canonical title, authors, venue/status, and persistent identifier from a primary source;
2. record the exact paper version used for coding;
3. attach evidence for every `X` or `~` matrix assignment;
4. distinguish what the authors actually intervened on from what they merely observed or discussed;
5. record whether the study supports causal, correlational, simulated, or descriptive claims;
6. separate paper-level contributions from implementation details inferred from repositories;
7. mark aliases/acronyms so duplicate references cannot re-enter the ledger under different names;
8. retain relevant null/negative findings, not only positive optimization results;
9. note whether a work is a direct EAGE neighbor, a method antecedent, a motivating example, or merely a taxonomy pressure test;
10. reconcile the paper bibliography back against this ledger so no cited work exists only in prose.

---

## 13. Planned use in the EAGE paper

This working artifact should feed at least three paper elements:

1. **Motif figure:** a compact visual vocabulary of recurring structural motifs, explicitly composable and non-exhaustive.
2. **Prior-work/toolbox matrix:** evidence that apparently separate papers repeatedly instantiate common intervention and analysis methods.
3. **3 x N evaluation design:** choose three reference workflows spanning different motif/control mixtures, then apply multiple literature-grounded EAGE interventions to one primary engineering artifact and smaller demonstrations to the others.

The final paper should cite primary sources for every coded paper and should not rely on this working matrix as authority. Before publication, each row should be checked against the latest paper version and tagged with exact evidence for each assigned category.

The intended disciplinary claim remains:

> **Researchers keep independently rebuilding pieces of an engineering toolbox that does not yet exist as a coherent discipline and substrate. EAGE names and organizes that toolbox; GIWRI demonstrates that substantial parts of it can be operationalized generically.**
