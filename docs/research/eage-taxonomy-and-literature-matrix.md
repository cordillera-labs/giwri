# EAGE taxonomy and literature matrix

**Status:** working research taxonomy, reference-audit ledger, and literature-coding artifact  
**Scope:** recurring structures, control mechanisms, semantic purposes, empirical intervention/analysis methods, and adjacent literature used to pressure-test EAGE  
**Reference audit:** reconciled 2026-09-04 against the EAGE paper plan, background/literature-agenda docs, and the accumulated EAGE literature-watch corpus.

This document is deliberately separate from the paper plan. Its purpose is to let the taxonomy change under contact with real systems without repeatedly rewriting the paper narrative, and to prevent references from disappearing as the literature corpus grows.

The central hypothesis is not that EAGE invents the individual structures or experimental methods below. It is that recent agent-system research repeatedly reconstructs subsets of a common engineering vocabulary and toolbox.

> **In an immature engineering domain, ordinary engineering questions become research papers.**

The matrix should make that claim inspectable rather than rhetorical.

---

## 1. Coding principles

1. **Motifs are composable, not mutually exclusive workflow classes.**
2. **Structure and purpose are distinct.** The same shape can implement decomposition, diversification, verification, redundancy, or load partitioning.
3. **Authored, statically recovered, and realized graphs are distinct objects.** A source program may imply dependencies that can be recovered statically; runtime execution may realize only a subset or dynamically instantiate declared multiplicity.
4. **Runtime realization is distinct from authored structure.** Conditional routing, mapped expansion, and runtime topology adaptation describe how possibilities become executions.
5. **Longitudinal evolution is distinct from within-run control.** A workflow that produces and evaluates descendant workflow/project states operates across graph revisions.
6. **Intervention methods are not motifs.** Ablation, fault injection, replacement, repartitioning, and policy changes are experimental treatments.
7. **Analysis methods are not interventions.** Traversal reconstruction, static dependency recovery, boundedness analysis, or failure attribution may consume evidence without changing a treatment graph.
8. **No category is presumed exhaustive or novel.** Categories survive only if they distinguish recurring engineering questions in actual systems.
9. **GIWRI remains semantically generic.** These are EAGE/workflow-analysis terms, not kernel node types.
10. **The reference ledger is broader than the paper's final bibliography.** A work may be retained as an antecedent, boundary case, positioning neighbor, or taxonomy pressure test.
11. **Unverified coding remains provisional.** Inclusion does not imply every matrix mark has been checked against the final paper version.
12. **Structural proxies are hypotheses, not truths.** Edge count, depth, sparsity, centrality, and similar metrics must be validated against actual outcomes/costs before being treated as engineering quantities.

---

## 2. Graph representation layers

Recent literature makes it useful to distinguish several representations that are often collapsed into “the graph”:

```text
authored workflow / agent program
        |
        +--> explicit declared graph, when available
        |
        +--> statically recovered dependency graph, when inferred from code/framework semantics

runtime execution
        |
        +--> declared expansions / routing decisions
        |
        +--> realized traversal and attempt history
        |
        +--> observed interaction / artifact / communication graph

longitudinal history
        |
        +--> descendant workflow/project states and promotion lineage
```

**AgentFlow** is especially relevant to the static-recovery layer: it constructs a framework-independent Agent Dependency Graph from ordinary agent programs. GIWRI normally starts from an explicit authored graph, but EAGE as a discipline should not require every studied system to do so.

**From Agent Loops to Structured Graphs: A Scheduler-Theoretic Framework for LLM Agent Execution** occupies a different layer: it is a position/design paper arguing that implicit agent loops should be lifted into explicit immutable graph plans with separated planning/execution/recovery and bounded escalation. It explicitly does **not** provide a production implementation or empirical results. This makes it a strong positioning neighbor for GIWRI: it argues that a GIWRI-like substrate should exist, while GIWRI's contribution is to implement durable generic semantics and use them empirically.

---

## 3. Reference-audit ledger

### 3.1 Agentic graph, harness, orchestration, and trace corpus

| Work | EAGE relevance | Current disposition |
|---|---|---|
| **Graph Engineering in the Era of LLM Agents: From Individual Intelligence to System Intelligence** | Explicitly names graph engineering as a system-design layer | positioning / related work |
| **From Agent Loops to Structured Graphs: A Scheduler-Theoretic Framework for LLM Agent Execution** | Explicit immutable structured plans, scheduler framing, bounded recovery; design/position paper without production implementation or empirical results | GIWRI substrate-positioning neighbor |
| **AgentFlow: Building Agent Dependency Graphs for Static Analysis of Agent Programs** | Framework-independent static dependency recovery from heterogeneous agent code | static graph recovery |
| **When Agents Do Not Stop: Uncovering Infinite Agentic Loops in LLM Agents** | Detects effectively unbounded feedback paths in 6,549 repositories using Agentic Loop Dependence Graphs | boundedness / control safety |
| **E2-Explainer** | Edge-level intervention and critical-subgraph extraction | toolbox + topology |
| **AgentChaos** | Controlled runtime fault injection | toolbox: fault injection |
| **AGENTCHAOSBENCH** | Paired faulty/control traces across fault classes | faults + diagnosis |
| **Observability and Fault Injection for LLM-Based Multi-Agent Systems in Software Engineering (`llmmas-otel`)** | Trace instrumentation plus targeted fault injection | instrumentation + faults |
| **Right-Sizing LLM-Agent Decomposition in VAT Determination** | Controlled worker-partition sweep with repeated matched trials | repartitioning |
| **The Interaction Tax** | Controlled information-sharing intervention; communication can erase useful diversity | topology / information flow |
| **Towards Traffic Modelling of Multi-Agent Systems: The Role of Coordination Topology** | Varies topology while measuring systems/network consequences | topology + resource characterization |
| **Agent Behavioral Contracts II: Certifying Compositional Reliability Without Assuming Independence** | Demonstrates dependent co-failure among redundant agents | dependence / reliability |
| **ACES** | Paired component-present/component-absent trials | component intervention |
| **Candidate supply and answer selection shape the value of LLM judging** | Fixed upstream candidates with downstream selection intervention | evaluator / fixed-evidence replay |
| **GRAFT: Global Optimization and Inference-Time Region Grafting for Agentic Workflows** | Replaces local workflow regions while preserving global consistency | topology / region intervention |
| **ProgRouter** | Runtime routing from observed progress state | adaptive control |
| **When Evidence Shapes Collaboration: Knowledge-Conditioned Topology Generation for Multi-Agent Systems (K-GAT)** | Evidence-conditioned collaboration topology | topology adaptation |
| **RGA-Designer** | Reward-guided communication-topology generation | topology optimization |
| **Codebook Agent: Amortized Topology Design for LLM Multi-Agent Systems** | Topology design plus direct evidence that structural proxies such as edge count can misrepresent actual token cost | topology + proxy validation |
| **Eureka** | Dynamic obligation graphs, local topology formation, architecture evolution | adaptive topology + longitudinal evolution |
| **PILOT in the Loop** | Live supervisor redirection/abort and later experience distillation | supervisor steering + longitudinal adaptation |
| **Thinkingbox: One Success Isn't Reliability...** | Repeated stateful workflow executions with full traces and terminal-state checking | repeated execution / reliability |
| **Graphectory / Graphectory Viewer** | Realized trajectory graphs and success/failure comparison | traversal analysis |
| **Automata from Agent Traces: Failure and Next-Step Prediction** | Behavioral state-transition models inferred from populations of traces | behavioral topology inference |
| **Adaptive Influence Graphs for Failure Attribution in Multi-Agent Systems** | Influence/dependency graph traversal for failure localization | failure attribution |
| **LEDGER: Claim-to-Evidence Trace Graphs for Auditing LLM Agents** | Layered trace/evidence representation | provenance / auditability |
| **Evidence-Calibrated Runtime Reconstruction for Agent Skills Across Heterogeneous Coding Agents** | Separates immutable events, deterministic relations, inferred diagnoses, controlled outcomes | evidence model / reconstruction |
| **Parsing the Stream: A Live Trace Model for Long-Horizon Agents and Their Observers** | Append-only event ledger folded into typed run state and views | evidence model / instrumentation |
| **Monitoring Web Agents Without Internal Signals: Observable Trajectories and Key-Step Supervision** | Distinguishes valid prefixes from first unrecovered critical-error boundary; supports early intervention | failure-onset localization |
| **EarlyEval: Cheaper Agent Evaluation via Early Outcome Prediction** | Empirically calibrated early stopping from partial execution | budget termination / evaluation policy |
| **Architectural Implications of Agentic AI Workflows** | Links workflow structure to resource demand and critical paths | systems characterization |
| **Constraint Weakening in LLM Agent Workflows** | Shows handoff representation can weaken constraints across edges | information-flow semantics |
| **Natural-Language Workflows Are Not Software Yet: Artifact-Driven Compilation for Reliable Agent Execution (Artic)** | Explicit artifacts/branches/loops with static analysis and dry-run refinement | workflow representation |
| **DS-Lighting: Making Agent Harnesses Explicit for Data-Science Automation** | Explicit harness layers and controlled ablations | harness representation + ablation |
| **JIT-Agent: Scaling Harness Intelligence via Just-in-Time Harness Evolution** | Machine-generated/repaired archived harness configurations | harness evolution |
| **StarHarness: Evolving Harnesses with Stratified Search for Enterprise Environments** | Evolves prompts/tools/subagents/loops/state with held-out selection | longitudinal harness engineering |
| **HarnessEvolve: Learning from Reference Trajectories for Reliable Agent Self-Evolution** | Reference-trajectory diagnosis, gated harness updates, held-out validation | longitudinal promotion / gating |
| **Harness-of-Harness: Multi-Day Autonomous Software Development with Continual Improvement** | Repeated autonomous improvement cycles with versioned project history | longitudinal project evolution |
| **SafeEvolve: Harness-Policy Co-Evolution from Agent Experience for Safety Alignment** | Converts trajectory evidence into bounded, auditable, reversible harness updates and co-evolves policy | longitudinal component evolution |
| **MASkills: Continual Skills Optimization for Multi-Agent LLM Systems** | Skill-conditioned hierarchical credit assignment, refinement, induction, consolidation, pruning | component-level longitudinal credit |
| **OptiMAS: Automatically Optimize Multi-Agent System** | Uses trajectories/task feedback to modify MAS configuration/architecture | longitudinal architecture optimization |
| **FlowScout** | Mines historical executions into coordination graph and refines topology | history-guided topology evolution |
| **FlowEvo** | Compiles successful workflows into persistent skills and tracks downstream utility/negative transfer | experience distillation + longitudinal utility |
| **WikiSkill** | Separates raw experience, accumulated knowledge, executable skills | cumulative engineering knowledge |
| **Praxist: From Experimental Artifacts to Solution Lineages** | Typed evidence graph, evaluation, findings, solution lineages | longitudinal evidence / lineage |
| **Beyond Scaling / Experience Graph Memory** | Persistent experience graph for accumulated optimization knowledge | longitudinal memory |
| **SwarmWorld** | Coordination through persistent shared artifacts/environment | shared-artifact coordination |
| **Form Without Function: Agent Social Behavior in the Moltbook Network** | Sparse reciprocity and shallow realized conversation despite apparent social graph | realized communication topology; secondary |
| **Structural Divergence Between AI-Agent and Human Social Networks in Moltbook** | Heavy-tailed asymmetric connectivity and low reciprocity | realized communication topology; secondary |
| **Learning to Evaluate Before Improving** | Evaluation-first workflow design | evaluator placement; secondary |

### 3.2 Mature cross-domain seed references already present in background docs

| Work / literature seed | Domain | EAGE question it informs |
|---|---|---|
| **Product lifecycle-oriented quality and productivity improvement based on stream of variation methodology** (2007; DOI `10.1016/j.compind.2007.06.023`) | multistage manufacturing | propagation of variation/quality through stages |
| **Allocation of quality control stations in multistage manufacturing systems** (2011; DOI `10.1016/j.cie.2010.12.022`) | manufacturing quality engineering | evaluator/inspection placement under cost trade-offs |
| **Markov modeling and analysis of multi-stage manufacturing systems with remote quality information feedback** (2015; DOI `10.1016/j.cie.2015.06.012`) | multistage manufacturing | feedback, quality propagation, system outcomes |
| **A methodology for data-driven adjustment of variation propagation models in multistage manufacturing processes** (2023; DOI `10.1016/j.jmsy.2023.02.005`) | manufacturing systems | model calibration from observed evidence |
| **Stochastic deep Koopman model for quality propagation analysis in multistage manufacturing systems** (2023; DOI `10.1016/j.jmsy.2023.10.012`) | manufacturing systems | stochastic propagation/predictive modeling |
| **Soundness of workflow nets: classification, decidability, and analysis** (2011) | workflow nets / Petri nets | formal structural properties and termination/soundness |

The background agenda additionally retains broader literature families: Stream of Variation; multistage quality/variation-source identification; workflow nets and stochastic Petri nets; process mining; predictive process monitoring; event-log-driven business-process simulation; scientific-workflow provenance; reliability engineering; process systems engineering and fault diagnosis; operations research and queueing; design of experiments and causal inference; discrete-event simulation; system identification; HAZOP/FMEA; fault-tree/event-tree analysis; Zero Defect Manufacturing; and virtual metrology.

---

## 4. Structural motif taxonomy

| Motif | Structural signature | Common engineering question |
|---|---|---|
| **Pipeline** | staged A -> B -> C transformation | Which stage contributes cost, quality, latency, or failure? |
| **Fan-out / gather** | one state produces multiple child computations that later collect | How much multiplicity is useful? |
| **Hierarchical decomposition** | parent/planner partitions a problem into subordinate work | Is the partition appropriate, and at what granularity? |
| **Diversification / selection** | alternatives are generated and one or more selected | Does diversity improve the selected result enough to justify cost? |
| **Verification** | one or more computations challenge an upstream claim/artifact | Does verification detect meaningful failures, and where should it occur? |
| **Corrective recurrence / refinement** | evaluation routes work through bounded semantic revision | When do additional revisions stop paying for themselves? |
| **Redundant replication** | multiple computations intentionally attempt equivalent work | Does redundancy improve reliability given correlated failure? |
| **Merge / synthesis** | heterogeneous predecessor results are combined | Which inputs contribute, conflict, or introduce failure? |
| **Shared-artifact / stigmergic coordination** | later computation observes persistent artifacts/environment modified earlier | What coordination occurs through state without direct messaging? |
| **Peer communication cohort** | concurrently active agents exchange messages over a communication topology | Which communication edges/payloads contribute? |

`Peer communication cohort` remains EAGE vocabulary even though direct inter-Activation communication is outside initial GIWRI scope.

---

## 5. Control and graph-realization mechanisms

| Mechanism | Description | Distinguishing question |
|---|---|---|
| **Conditional routing** | observed state chooses among declared downstream paths | Is the routing policy selecting useful computation? |
| **Recovery routing** | failure/degraded outcome selects remediation path | Does recovery improve terminal outcomes relative to fail/redo? |
| **Retry** | another physical attempt for the same semantic activation | What retry budget/policy is justified? |
| **Mapped expansion** | runtime collection determines multiplicity at declared expansion site | How do cardinality, per-item outcomes, and scheduling interact? |
| **Supervisor steering** | supervisory process redirects/interrupts/constrains active subordinate work | Does live intervention outperform recurrence/restart? |
| **Runtime adaptive routing** | component/path choice changes during execution based on state/progress | When does adaptation justify overhead? |
| **Runtime topology adaptation** | connectivity/local architecture changes during execution | Which topology changes help under which evidence? |
| **Budget termination** | execution/recurrence/fan-out stops under cost/time/confidence/attempt limits | Where is the useful stopping envelope? |
| **Feedback-path boundedness** | every potentially repeating costly/state-growing feedback path has an effective bound | Can the system re-enter a nominally bounded local loop indefinitely through a larger path? |

The boundedness distinction is motivated directly by **When Agents Do Not Stop**: local retry bounds do not by themselves establish that the full agentic feedback path is effectively bounded.

---

## 6. Longitudinal mechanisms

| Mechanism | Description | Engineering question |
|---|---|---|
| **Descendant generation** | execution proposes a new workflow/project/configuration state | What changed, and why? |
| **Evaluation / qualification** | descendant tested against explicit evidence/held-out work | Does it improve the intended properties? |
| **Promotion / gating** | evidence controls whether descendant becomes selected state | What evidence is sufficient to advance/reject? |
| **Historical evidence reuse** | prior execution evidence informs later design/execution | Which evidence transfers? |
| **Experience distillation** | executions become reusable skills/rules/memories/knowledge | What survives distillation and what is lost? |
| **Component-level longitudinal credit** | later outcomes are attributed to particular evolving skills/components | Which pieces earned continued retention or modification? |
| **Architecture evolution** | graph/harness structure changes over successive generations | Which structural changes persist, regress, or interact? |

---

## 7. Semantic purposes of multiplicity and control

- **decomposition** — divide a problem into distinct subproblems;
- **diversification** — obtain alternative solutions or reasoning paths;
- **verification** — independently challenge a result;
- **redundancy** — tolerate stochastic/component failure;
- **aggregation** — combine partial evidence/results;
- **selection** — choose among alternatives;
- **refinement** — improve an artifact iteratively;
- **routing** — choose computation based on observed state;
- **recovery** — restore progress after failure/degradation;
- **adaptation** — change future computation using accumulated evidence;
- **coordination** — exchange information or modify shared state to influence peers;
- **load partitioning** — distribute work for throughput/resource reasons.

Identical topology does not imply identical statistical interpretation. Three parallel agents solving the same problem for diversity are not equivalent to three agents verifying a claim or processing independent shards.

---

## 8. EAGE empirical-method taxonomy

### 8.1 Controlled interventions

| Method | Treatment variable | Typical question |
|---|---|---|
| **Node ablation** | remove/bypass component | Does this component contribute? |
| **Edge ablation** | remove information/dependency path | Does this edge contribute? |
| **Component substitution** | replace model/prompt/tool/node implementation | Which implementation is preferable under matched context? |
| **Repartitioning / decomposition sweep** | change boundaries/number of subproblems | Is the decomposition well chosen? |
| **Topology intervention** | alter graph connectivity | Which coordination structure works best? |
| **Information-flow intervention** | alter visibility/payload/compression/timing/direction | What information actually needs to cross this edge? |
| **Evaluator intervention** | insert/remove/replace/relocate evaluator/selector | Is evaluation helping, and where? |
| **Controlled fault injection** | introduce known failure/degradation | Does the graph detect, contain, recover? |
| **Retry/recovery intervention** | alter attempt/recovery policy | Which response to failure is justified? |
| **Recurrence-budget sweep** | alter maximum revisions/loops | Where do returns diminish? |
| **Fan-out/resource sweep** | alter multiplicity/concurrency/budget | What quality/reliability/cost frontier results? |
| **Runtime-policy comparison** | replace adaptive routing/steering policy | Does adaptation outperform simpler fixed policy? |
| **Fixed-evidence replay** | hold upstream evidence constant while varying downstream logic | Which downstream component caused the delta? |
| **Promotion/gating intervention** | alter descendant-selection evidence threshold/rule | Which advancement policy avoids regressions? |
| **Cross-lineage descendant comparison** | compare explicit historical descendants | Which changes survive repeated contexts? |
| **Stopping-policy intervention** | alter early-stop/confidence/budget rule | When is further execution no longer worth its cost? |
| **Proxy/metric validation** | compare structural proxy against directly measured execution property | Does the proxy actually measure what engineers think it measures? |

### 8.2 Observational / analytical methods

| Method | Evidence consumed | Typical question |
|---|---|---|
| **Static dependency recovery** | source code/framework semantics | What agentic graph is implied by this program? |
| **Feedback-path boundedness analysis** | static/recovered control graph + bounds | Can any costly/state-growing path repeat without effective bound? |
| **Traversal reconstruction** | execution events/trajectories | What graph did the system actually execute? |
| **Behavioral topology inference** | populations of traces | What recurring state/transition structure emerges? |
| **Failure-onset localization** | temporally ordered trajectory evidence | Where did a still-valid execution first become unrecoverably wrong? |
| **Failure attribution** | dependency/influence/trace graph | Where did terminal failure originate? |
| **Artifact/evidence provenance analysis** | artifact lineage/typed relations | Which observations support a claim/outcome? |
| **Cost/resource characterization** | timing/tokens/compute/network/storage | What systems behavior does this graph induce? |
| **Dependence analysis** | joint outcomes across agents/attempts | Are apparent redundant observations actually independent? |
| **Longitudinal utility analysis** | descendants/components and later outcomes | Did a retained change remain useful over time? |
| **Component-level longitudinal credit attribution** | trajectories + evolving component histories | Which skill/component should receive credit/blame for improvement? |

---

## 9. Literature-to-toolbox matrix

`X` means central/explicit; `~` means materially present but secondary. Coding remains provisional until primary-source verification.

| Work | Ablation | Faults | Repartition | Topology / info flow | Evaluator / selection | Runtime / stopping policy | Reconstruction / attribution | Longitudinal evolution |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **AgentFlow** |  |  |  |  |  |  | X |  |
| **When Agents Do Not Stop** |  |  |  | ~ |  | X | X |  |
| **E2-Explainer** | X |  |  | X |  |  | ~ |  |
| **AgentChaos** |  | X |  |  |  |  | ~ |  |
| **AGENTCHAOSBENCH** |  | X |  |  |  |  | X |  |
| **llmmas-otel** |  | X |  |  |  |  | X |  |
| **Right-Sizing LLM-Agent Decomposition** |  | ~ | X | ~ |  |  |  |  |
| **Interaction Tax** | ~ |  |  | X |  |  |  |  |
| **Traffic Modelling** |  |  |  | X |  |  | X |  |
| **ACES** | X |  |  |  | ~ |  |  |  |
| **Candidate supply / answer selection** |  |  |  |  | X |  | ~ |  |
| **Agent Behavioral Contracts II** |  |  |  | ~ |  |  | X |  |
| **GRAFT** |  |  |  | X |  | X |  | ~ |
| **ProgRouter** |  |  |  | ~ |  | X |  |  |
| **K-GAT** |  |  |  | X |  | X |  |  |
| **RGA-Designer** |  |  |  | X |  | X |  | ~ |
| **Codebook Agent** |  |  |  | X |  | X | X | ~ |
| **Eureka** |  |  | X | X | ~ | X | ~ | X |
| **PILOT in the Loop** |  |  |  | ~ | ~ | X | X | X |
| **Thinkingbox** |  |  |  |  | ~ |  | X |  |
| **Graphectory** |  |  |  |  |  | ~ | X |  |
| **Automata from Agent Traces** |  |  |  |  |  |  | X | ~ |
| **Adaptive Influence Graphs** |  |  |  |  |  |  | X |  |
| **LEDGER** |  |  |  |  |  |  | X | ~ |
| **Evidence-Calibrated Runtime Reconstruction** |  | X |  |  |  |  | X | ~ |
| **Parsing the Stream** |  |  |  |  |  |  | X | ~ |
| **Monitoring Web Agents Without Internal Signals** |  |  |  |  |  | X | X |  |
| **EarlyEval** |  |  |  |  | ~ | X | X |  |
| **Constraint Weakening** | ~ |  |  | X |  |  | ~ |  |
| **Praxist** |  |  |  |  | X |  | X | X |
| **FlowScout** |  |  |  | X |  | X | ~ | X |
| **FlowEvo** | ~ |  |  | ~ | X |  | ~ | X |
| **WikiSkill** |  |  |  |  | ~ |  | ~ | X |
| **MASkills** |  |  |  | ~ |  | X | X | X |
| **SafeEvolve** | ~ |  |  | ~ | X | X | X | X |
| **OptiMAS** |  |  |  | X | ~ | X | ~ | X |
| **StarHarness** | ~ |  |  | X | X | X | X | X |
| **HarnessEvolve** | ~ |  |  | ~ | X | X | X | X |
| **JIT-Agent** |  |  |  | X | ~ | X | ~ | X |
| **Harness-of-Harness** |  |  |  | ~ | X | ~ | ~ | X |
| **DS-Lighting** | X |  | ~ | ~ | X |  | ~ |  |

**From Agent Loops to Structured Graphs** is intentionally not scored as an empirical toolbox row because the paper explicitly presents an experimental design for future validation rather than reported empirical results. It belongs in the substrate/positioning layer, not as evidence that those experiments were executed.

---

## 10. Literature-to-structure matrix

| Work / system | Pipeline | Fan-out | Decomposition | Diversify/select | Verify | Recurrence | Adaptive control | Longitudinal evolution | Shared-state / communication |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **From Agent Loops to Structured Graphs** | X | ~ | ~ |  | ~ | X | ~ |  |  |
| **When Agents Do Not Stop** | X | ~ | ~ |  |  | X | ~ |  | X |
| **Thinkingbox workflows** | X | ~ | ~ |  | X | ~ | ~ |  | X |
| **Right-Sizing LLM-Agent Decomposition** | X | X | X |  | ~ |  |  |  |  |
| **Interaction Tax** |  | X |  | X |  |  | ~ |  | X |
| **Traffic Modelling** | ~ | X |  |  |  |  | ~ |  | X |
| **GRAFT** | X | ~ | ~ |  | ~ | ~ | X | ~ |  |
| **Eureka** | X | X | X | ~ | X | X | X | X | ~ |
| **PILOT in the Loop** | X |  |  |  | X | X | X | X | ~ |
| **ProgRouter** | X |  |  |  |  |  | X |  |  |
| **K-GAT** | ~ | X |  | ~ | X |  | X |  | X |
| **RGA-Designer** | ~ | X |  | ~ | ~ |  | X | ~ | X |
| **Codebook Agent** | ~ | X |  | ~ | ~ |  | X | ~ | X |
| **SwarmWorld** |  | ~ |  |  |  | X | X | X | X |
| **Praxist** | X | X | X | X | X | X | ~ | X | X |
| **FlowScout** | X | X | ~ | X | ~ |  | X | X |  |
| **FlowEvo** | X | ~ | ~ | ~ | X | X | ~ | X |  |
| **MASkills** | X | X | ~ | ~ | X | X | X | X | X |
| **SafeEvolve** | X | ~ | ~ |  | X | X | X | X |  |
| **OptiMAS** | X | X | X | ~ | X | X | X | X | X |
| **StarHarness** | X | X | X | X | X | X | X | X | ~ |
| **HarnessEvolve** | X | ~ | ~ |  | X | X | X | X |  |
| **Harness-of-Harness** | X | ~ | X | ~ | X | X | ~ | X |  |
| **Artic** | X | ~ | ~ |  | X | X | X |  | X |

This table should eventually code concrete graph fragments rather than infer structure only from high-level descriptions.

---

## 11. Ordinary engineering questions represented as research contributions

| Ordinary engineering question | Example recent research manifestation |
|---|---|
| What graph does this program actually define? | AgentFlow |
| Can this feedback path run forever? | When Agents Do Not Stop; workflow-net soundness antecedents |
| Does this component contribute? | ACES; E2-Explainer; ablation studies |
| Is this decomposition appropriate? | Right-Sizing LLM-Agent Decomposition |
| What happens when this component fails? | AgentChaos; AGENTCHAOSBENCH; llmmas-otel |
| Does redundancy actually improve reliability? | Agent Behavioral Contracts II |
| Is this communication structure useful? | E2-Explainer; Interaction Tax; Traffic Modelling; K-GAT; RGA-Designer; Codebook Agent |
| Does this topology metric actually correspond to cost? | Codebook Agent |
| What information needs to cross this boundary? | Constraint Weakening; Interaction Tax; E2-Explainer |
| Is this evaluator/selector helping? | Candidate supply and answer selection; ACES |
| Where should an evaluator/inspection point go? | candidate-selection studies; Allocation of quality control stations in multistage manufacturing systems |
| Is this recovery/adaptation policy effective? | GRAFT; PILOT; ProgRouter; Eureka |
| When should we stop spending compute on this run? | EarlyEval; budget/recurrence studies |
| What does the system actually do in operation? | Graphectory; Automata from Agent Traces; LEDGER; Parsing the Stream |
| When did the run first become unrecoverably wrong? | Monitoring Web Agents Without Internal Signals |
| Which component caused the failure? | Adaptive Influence Graphs; manufacturing variation-source identification; process FDD |
| Which evolving skill/component deserves credit? | MASkills; SafeEvolve; FlowEvo |
| Should this revision replace the previous one? | HarnessEvolve; StarHarness; OptiMAS; SafeEvolve |
| Can prior executions improve later designs? | Praxist; FlowScout; FlowEvo; WikiSkill; HarnessEvolve; MASkills |
| Does graph structure alter infrastructure behavior? | Traffic Modelling; Architectural Implications of Agentic AI Workflows |
| How does quality/failure propagate through stages? | Stream-of-Variation and multistage-manufacturing literature |
| Can a process model be calibrated from historical traces? | variation-propagation calibration; process mining; Automata from Agent Traces |

These are not all novel scientific questions. That is the point.

> **The proliferation of one-off agent architecture experiments is not evidence that the engineering problem has been solved; it is evidence that the experimental apparatus has not yet become infrastructure.**

> **EAGE asks what happens when methods currently distributed across separate research papers are placed on the same engineer's workbench.**

The scheduler-theoretic structured-graph paper sharpens this further: parts of the literature are now explicitly arguing for the **substrate itself**, while other papers independently rebuild individual analyses and interventions on top of bespoke systems.

---

## 12. Taxonomy pressure tests and open questions

- Is **supervisor steering** sufficiently recurrent and structurally distinct to remain its own control mechanism?
- Should **verification** be a structural motif, semantic purpose, or both depending on representation?
- Is **selection** best part of diversification/selection or a generic control operation over heterogeneous predecessors?
- When does **shared-artifact coordination** differ meaningfully from ordinary artifact dependency?
- How should EAGE describe direct communicating cohorts without making communication a prerequisite for agentic computation graphs?
- Should **runtime topology adaptation** and **runtime routing** remain separate categories?
- Does **feedback-path boundedness** belong under control semantics, static analysis, or both? Current evidence suggests both views are useful.
- Should **budget termination** distinguish hard deterministic bounds from learned/calibrated stopping policies?
- Which longitudinal mechanisms are graph-specific versus generic experiment/version-management concepts?
- Is **component-level longitudinal credit** general enough to retain, or should it remain a specialization of longitudinal utility analysis?
- How should static dependency graphs recovered from code be reconciled with explicit authored workflow graphs and realized traces?
- Which methods require causal treatment assignment, and which are properly observational analyses?
- Which mature process/reliability concepts should be adopted directly rather than renamed?
- Does **proxy/metric validation** deserve a first-class method category? Codebook Agent suggests yes: structural proxies can be directionally wrong about actual runtime cost.

---

## 13. Publication-readiness audit procedure

Before freezing the related-work taxonomy, each candidate citation should:

1. resolve canonical title, authors, venue/status, persistent identifier from a primary source;
2. record exact paper version used for coding;
3. attach evidence for every matrix assignment;
4. distinguish interventions from observations/discussion;
5. record whether claims are causal, correlational, simulated, formal, or descriptive;
6. separate paper contributions from repository implementation details;
7. record aliases/acronyms to prevent duplicate references;
8. retain relevant null/negative findings;
9. mark each work as direct EAGE neighbor, substrate-positioning neighbor, method antecedent, motivating example, or taxonomy pressure test;
10. explicitly distinguish proposals/designs from implemented/evaluated systems;
11. reconcile final bibliography against this ledger so no cited work exists only in prose.

---

## 14. Planned use in the EAGE paper

This artifact should feed at least four paper elements:

1. **Representation figure:** authored program/graph -> statically recovered graph -> runtime-realized graph/trace -> longitudinal descendants.
2. **Motif/control figure:** compact structural motifs plus separate control/realization mechanisms.
3. **Prior-work/toolbox matrix:** evidence that apparently separate papers repeatedly instantiate common intervention and analysis methods.
4. **3 x N evaluation design:** three structurally different workflows with multiple literature-grounded interventions on one primary specimen.

The final paper should cite primary sources for every coded paper and should not rely on this working matrix as authority.

The intended disciplinary claim remains:

> **Researchers keep independently rebuilding pieces of an engineering toolbox that does not yet exist as a coherent discipline and substrate. EAGE names and organizes that toolbox; GIWRI demonstrates that substantial parts of it can be operationalized generically.**

And the newly sharpened GIWRI positioning is:

> **Recent work increasingly argues that explicit, immutable, bounded, inspectable graph execution should replace opaque agent loops. GIWRI should not claim to have invented that need. It should demonstrate the harder next step: build the substrate, preserve durable evidence, and use it to do empirical graph engineering repeatedly rather than once.**