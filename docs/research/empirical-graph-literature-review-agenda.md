# Empirical graph engineering literature-review agenda

GIWRI's empirical graph-engineering research should not assume that the most useful prior art will describe itself as an agent framework, workflow engine, or even computer science.

The research object is a **network of process stages whose local behavior, failures, delays, decisions, and recovery mechanisms determine downstream system behavior**. Mature engineering disciplines have studied neighboring forms of that problem for decades.

This document defines three primary literature-review tracks to run before GIWRI settles the higher-level measurement, simulation, and experimental interfaces for agentic graphs:

1. **multistage manufacturing defect and quality propagation**;
2. **process and chemical systems engineering**;
3. **computer-science research on empirical workflow behavior**.

Supporting literature from reliability engineering, operations research, statistics, safety engineering, process mining, queueing theory, discrete-event simulation, system identification, and design of experiments should be incorporated wherever it answers the graph-level questions more directly.

These are not reviews of which workflow engines are best. The goal is to find methods for **measuring, diagnosing, perturbing, comparing, and predicting graph behavior**.

## Common review questions

Each literature track should be read against the same GIWRI questions.

### Observation

- What is treated as a process node, stage, transition, branch, loop, inspection point, or recovery operation?
- Which variables are measured at each stage?
- How are latency, throughput, quality, yield, resource use, and failures represented?
- How are correlations between upstream events and downstream outcomes separated from causal claims?
- How are rare paths or rare defects handled statistically?

### Propagation and attribution

- How are defects, variation, failures, delays, or quality loss propagated through a process network?
- How are likely source stages or root causes inferred from downstream observations?
- How are interactions between multiple upstream causes represented?
- How are bottleneck stages identified?
- How is uncertainty in source attribution represented?

### Intervention

- How are process changes evaluated experimentally?
- Are stages, inspections, retries, rework paths, buffers, or controls ever removed or repositioned as treatments?
- How are matched controls or historical baselines constructed?
- How are fault injections or deliberately perturbed conditions used?
- What methods exist for deciding whether an apparently useful process element actually earns its cost?

### Prediction and simulation

- Which models predict end-to-end behavior from stage-level distributions?
- Which techniques support counterfactual changes to topology or policy?
- How are stochastic duration, failure, quality, rework, and routing represented?
- Which simulation methods remain useful when exact mechanistic models are unavailable?
- How are predictive models calibrated against later observed operation?

### Design and optimization

- How are inspection locations, redundancy, rework loops, buffers, process ordering, and resource allocation optimized?
- How are cost, latency, quality, reliability, and throughput handled as competing objectives?
- Which methods search graph structure rather than merely tuning parameters on a fixed graph?
- How is structural complexity priced?

### Transfer to agentic graphs

For every useful result, record:

- the original engineering problem;
- the mathematical/statistical model;
- assumptions required by the method;
- what evidence the method consumes;
- what intervention or prediction it supports;
- where an agentic graph violates its assumptions;
- the closest GIWRI concept;
- a candidate GIWRI metric, simulator feature, fault campaign, or reference workflow motivated by the result.

The review should prefer transferable mechanisms over vocabulary.

## Track 1: multistage manufacturing defect and quality propagation

This is likely one of the closest mature analogues to empirical agentic graph engineering.

A multistage manufacturing line contains serial and parallel process stages. Individual stages introduce variation, defects, delay, rework, or scrap; measurements may be sparse; downstream quality can reflect accumulated upstream effects; and inspection itself has a cost. The central engineering problem is often not simply whether a final product is defective, but **where the defect was introduced, how process variation propagated, what inspection or control point would have caught it earlier, and which process intervention improves final yield economically**.

That maps naturally onto agentic graphs:

| Manufacturing concept | Candidate agentic-graph analogue |
|---|---|
| process stage | Summon / activation class |
| part moving through stages | realized traversal / work item |
| defect introduction | execution, contract, or semantic failure introduced at a node |
| variation propagation | downstream quality or failure dependence on upstream outcomes |
| inspection station | evaluator / validation stage |
| rework loop | retry or control-graph recovery/revenance path |
| scrap | terminal rejected outcome |
| yield | accepted terminal-result rate |
| quality bottleneck | node or region dominating downstream failure/quality loss |
| defect escape | bad intermediate result surviving downstream gates |
| process capability | empirical node outcome distribution under a workload cohort |
| production-line throughput | Ritual completion throughput under resource constraints |

The analogy is not exact. Agent outputs can be semantic, high-dimensional, and history-dependent in ways physical workpieces are not. The manufacturing literature is useful precisely because it has had to build tractable models despite partial observability, stage interactions, noisy measurements, and probabilistic defects.

### High-priority manufacturing topics

The review should explicitly search:

- multistage manufacturing systems (MMS);
- multistage manufacturing processes (MMP);
- **Stream of Variation (SoV)** models;
- variation propagation and variation-source identification;
- quality propagation;
- defect propagation;
- quality bottleneck identification;
- root-cause analysis in multistage production;
- Zero Defect Manufacturing (ZDM);
- virtual metrology;
- in-process versus end-of-line inspection;
- allocation and optimization of quality-control stations;
- rework, scrap, and defect-escape models;
- serial/parallel line reliability and yield;
- multistage process monitoring;
- production anomaly propagation;
- state-space and Markov models of production quality;
- data-driven versus mechanistic quality-propagation models;
- simulation and Monte Carlo analysis of production-line quality;
- statistical process control for correlated multistage systems.

### Particularly interesting questions for GIWRI

- Can a Stream-of-Variation-like representation describe how agent-result quality changes across graph stages?
- Can downstream evaluator failures be attributed probabilistically to upstream nodes or paths rather than merely to the immediately preceding action?
- Can a graph have a useful analogue of a **quality bottleneck**, distinct from a latency bottleneck?
- What is the analogue of inspection-station placement for evaluator placement in an agentic graph?
- When does an early cheap evaluator save enough downstream compute to justify itself?
- How should the system represent a defect that is introduced upstream but only becomes observable several nodes later?
- Can defect-escape probability become a graph metric?
- Can historical graph traces calibrate an initially mechanistic graph model in the same way shop-floor measurements calibrate manufacturing models?
- Which manufacturing methods distinguish local process capability from propagated downstream quality?

### Seed literature to expand from

The full review should trace foundational references and subsequent work rather than stopping at these examples. Initial useful entry points include:

- Shi and related work on **Stream of Variation** methodology for multistage manufacturing systems, including state-space modeling of quality/variation propagation;
- J. V. Abellán-Nebot, J. Liu, F. R. Subirón and related work on variation-source identification and data-calibrated multistage process models;
- work on Markov modeling of quality propagation and quality-bottleneck identification in multistage manufacturing systems;
- literature on allocation of quality-control/inspection stations in multistage lines;
- recent Zero Defect Manufacturing and virtual-metrology work that predicts stagewise quality and traces quality evolution through production networks.

Representative starting papers identified in an initial scan include:

- *Product lifecycle-oriented quality and productivity improvement based on stream of variation methodology*, Computers in Industry (2007), DOI `10.1016/j.compind.2007.06.023`;
- *Allocation of quality control stations in multistage manufacturing systems*, Computers & Industrial Engineering (2011), DOI `10.1016/j.cie.2010.12.022`;
- *Markov modeling and analysis of multi-stage manufacturing systems with remote quality information feedback*, Computers & Industrial Engineering (2015), DOI `10.1016/j.cie.2015.06.012`;
- *A methodology for data-driven adjustment of variation propagation models in multistage manufacturing processes*, Journal of Manufacturing Systems (2023), DOI `10.1016/j.jmsy.2023.02.005`;
- *Stochastic deep Koopman model for quality propagation analysis in multistage manufacturing systems*, Journal of Manufacturing Systems (2023), DOI `10.1016/j.jmsy.2023.10.012`.

These are seeds, not yet a systematic review or endorsement of direct transfer.

## Track 2: process and chemical systems engineering

Chemical and process systems engineering are attractive analogues because complex process networks combine local transformations into global behavior under stochastic disturbances, imperfect measurement, nonlinear interactions, feedback, recycling, continuous dynamics, and safety constraints.

GIWRI's graph execution is discrete rather than a continuous chemical process, but the methodological questions overlap strongly:

- infer process state from incomplete measurements;
- detect deviations from normal operation;
- localize faults;
- model propagation through connected process units;
- distinguish disturbances from persistent structural faults;
- design feedback and recovery mechanisms;
- characterize stability and failure envelopes;
- simulate changes before modifying the physical process;
- use designed interventions to identify uncertain system behavior.

### High-priority process-engineering topics

The review should examine:

- process systems engineering (PSE);
- process-network synthesis and optimization;
- fault detection, isolation, and diagnosis (FDI/FDD);
- process monitoring;
- multivariate statistical process monitoring;
- system identification;
- state estimation;
- fault propagation models;
- signed directed graphs and causal process graphs;
- Bayesian-network and dynamic-Bayesian-network fault diagnosis;
- stochastic process systems;
- process reliability and availability;
- process control and fault-tolerant control;
- recycle loops and feedback stability;
- model predictive control as a conceptual comparison for graph-level prediction/control;
- hybrid mechanistic/data-driven models;
- Monte Carlo uncertainty propagation;
- sensitivity analysis;
- design of experiments for dynamic systems;
- hazard and operability studies (HAZOP);
- failure-mode and effects analysis (FMEA/FMECA);
- fault-tree and event-tree analysis;
- layers of protection analysis where relevant;
- process simulation and digital twins.

### Particularly interesting questions for GIWRI

- What tools exist for inferring which upstream process unit caused a downstream deviation when several routes are possible?
- How does process engineering distinguish a transient disturbance from a structural fault?
- How are feedback/recycle loops characterized statistically rather than only for one execution?
- Can stability or convergence concepts be usefully translated to bounded agent/evaluator recurrence?
- Which system-identification techniques can infer useful node/edge response models from historical GIWRI traces?
- What does a useful digital twin of an agentic graph look like if node behavior is only empirically characterized?
- Which uncertainty-propagation methods survive when node output distributions are non-Gaussian, multimodal, or sparse?
- How do safety-engineering methods reason about rare paths that must work despite little organic evidence?

The review should be careful not to force continuous-process mathematics onto discrete workflows merely because the analogy is appealing. The target is transferable reasoning machinery.

## Track 3: computer-science empirical workflow research

A dedicated CS review is mandatory because some or all of GIWRI's proposed questions may already have direct prior art under different names.

This review should look beyond implementation documentation for Airflow, Temporal, LangGraph, Snakemake, Nextflow, and similar systems. The target is **research that treats workflow structure and realized traces as objects of formal, statistical, empirical, or predictive analysis**.

### High-priority CS topics

Search areas should include:

- workflow nets and Petri-net workflow models;
- stochastic workflow nets and generalized stochastic Petri nets;
- workflow soundness and liveness;
- process mining;
- control-flow discovery from event logs;
- conformance checking;
- performance mining;
- predictive process monitoring;
- business-process simulation;
- simulation-model discovery/calibration from event logs;
- process enhancement and operational support;
- workflow reliability and exception handling;
- workflow patterns and anti-patterns;
- scientific-workflow provenance and retrospective analysis;
- trace analysis for distributed workflows;
- queueing-network models of workflows;
- probabilistic model checking of workflow systems;
- Markov-chain/Markov-decision-process models of workflow behavior;
- reliability-aware service composition;
- QoS-aware workflow scheduling and composition;
- workflow mutation or structural sensitivity analysis;
- business-process redesign evaluated against logs;
- causal process mining;
- counterfactual process analysis;
- process intervention and treatment-effect estimation;
- graph-ablation or topology-search methods for automated workflows;
- empirical studies of retry, timeout, branching, and exception policies;
- empirical agentic-workflow / LLM-agent topology research;
- multi-agent orchestration evaluation;
- automated prompt/workflow optimization where topology itself is a variable.

### Particularly important prior-art questions

The CS review should answer as explicitly as possible:

1. Has anyone proposed a general empirical discipline for comparing **workflow graph topology** from execution traces rather than comparing workflow engines?
2. What existing metrics correspond to GIWRI's proposed node coverage, edge coverage, path diversity, path entropy, traversal density, recurrence distributions, and recovery-path utilization?
3. How mature is work on estimating end-to-end latency distributions from stochastic node/edge models?
4. Are retry counts and exception/recovery policies ever fitted from empirical workflow evidence rather than set heuristically?
5. Are workflow structures systematically ablated or mutated and then compared under matched workloads?
6. Can process-mining methods infer likely causal responsibility for downstream failure, or do they mostly remain descriptive/correlational?
7. What work exists on counterfactual process redesign from event logs?
8. How are loops handled in performance mining and predictive process monitoring?
9. Which methods model branching probabilities conditional on upstream outcomes rather than as unconditional frequencies?
10. What work exists specifically for nondeterministic LLM/agent graphs where repeated identical inputs intentionally produce new samples?
11. Has any agentic-workflow research built calibrated simulators from historical node-level duration, failure, quality, and routing distributions?
12. What are the strongest negative results or known identifiability limits when trying to infer graph-level causality from execution logs alone?

### Seed CS literature families

Initial entry points include:

- workflow nets/Petri nets and the large literature around workflow **soundness**, including van der Aalst and collaborators;
- process mining, where realized event traces are used for discovery, conformance, enhancement, performance analysis, and increasingly prediction;
- stochastic workflow/Petri-net performance modeling;
- predictive process monitoring;
- event-log-driven business-process simulation and process redesign;
- scientific workflow provenance and performance analysis.

A representative formal starting point is *Soundness of workflow nets: classification, decidability, and analysis* (Formal Aspects of Computing, 2011). Recent work on discovering workflow nets from event logs containing concurrency and iteration is also relevant because GIWRI deliberately separates a static possible graph from realized iterative histories.

The agentic-workflow literature is moving quickly and requires a current search rather than reliance on remembered papers.

## Supporting tracks

The three reviews above should pull in additional fields when useful rather than treating discipline boundaries as hard walls.

### Reliability engineering

Useful for:

- component versus system reliability;
- series/parallel reliability models;
- repairable systems;
- common-cause failures;
- availability;
- reliability block diagrams;
- fault trees;
- importance measures for identifying components that dominate system reliability.

A particularly interesting GIWRI question is whether reliability **importance measures** have useful graph analogues for ranking Summons, edges, or recovery mechanisms by their contribution to terminal success.

### Operations research and queueing

Useful for:

- stochastic service networks;
- congestion and queueing delay;
- scheduling under resource ceilings;
- bottleneck analysis;
- resource allocation;
- throughput/latency trade-offs;
- fork/join networks;
- queueing networks with feedback.

These methods may provide a stronger basis for predicting wall-clock behavior under different Servitor counts than ad-hoc simulation alone.

### Design of experiments and causal inference

Useful for:

- factorial experiments over graph-policy parameters;
- interactions among retry, recurrence, evaluator placement, model choice, and fan-out;
- blocking by workload/model/version cohorts;
- sequential experimentation;
- treatment/control assignment;
- variance reduction;
- causal attribution rather than simple association;
- avoiding a combinatorial explosion of full graph variants.

### Discrete-event simulation

Likely useful as the first practical predictive machinery because GIWRI itself is naturally event-oriented. Historical distributions can drive simulated queueing, execution, failure, retry, branching, and recurrence without requiring an exact analytical solution.

## Review output format

Each full literature review should produce more than a bibliography.

For every substantial technique or research family, capture a record resembling:

```text
Concept:
Original domain:
Problem being solved:
Graph/process representation:
Observed variables:
Interventions supported:
Prediction supported:
Core assumptions:
Evidence required:
Known failure modes / identifiability limits:
Closest GIWRI analogue:
Potential GIWRI metric or feature:
Potential reference workflow experiment:
Transfer confidence:
Open questions:
```

Then synthesize across papers into a **mechanism/failure-mode matrix**, not a ranking of disciplines or software packages.

## Cross-domain synthesis questions

The deepest review should look for cases where different fields independently solved equivalent problems using different language.

Examples:

- manufacturing **quality bottleneck** vs reliability **importance** vs process-mining **performance bottleneck**;
- manufacturing **defect propagation** vs chemical **fault propagation** vs workflow **failure propagation**;
- inspection-station placement vs evaluator placement;
- manufacturing rework vs graph retry/recovery/revenance;
- process capability vs empirical node outcome distributions;
- digital twins / process simulators vs GIWRI graph simulation;
- fault injection / designed disturbances vs treatment campaigns;
- production yield vs accepted terminal-result rate;
- queueing fork/join networks vs fan-out/gather under finite Servitors;
- statistical process control vs longitudinal detection of graph behavior drift.

Where several mature disciplines converge on the same concept, GIWRI should prefer the most general underlying mechanism rather than borrowing one field's terminology prematurely.

## Immediate deliverables

Before freezing higher-level empirical interfaces or Ritual syntax around these features, the research program should produce:

1. a **manufacturing defect/quality propagation review** focused on multistage lines;
2. a **process/chemical systems review** focused on stochastic networks, fault propagation, diagnosis, control, and simulation;
3. a **CS empirical workflow review** focused on workflow nets, process mining, performance/reliability analysis, simulation, and direct agent-graph prior art;
4. a cross-domain terminology map;
5. a failure-mode/mechanism matrix;
6. a list of techniques worth prototyping in GIWRI;
7. a list of attractive analogies that fail under agentic nondeterminism and should explicitly be rejected;
8. additions to the reference-workflow corpus motivated by the literature.

The intent is not to establish a grand unified theory before GIWRI can run a shell command. Implementation can remain milestone-driven. The purpose of the review is to avoid hardening measurement and simulation semantics around assumptions that several mature engineering fields already know how to improve.
