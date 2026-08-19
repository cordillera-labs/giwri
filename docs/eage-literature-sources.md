# EAGE cross-domain literature source ledger

**Status:** shared incremental research ledger  
**Branch:** `agent/eage-cross-domain-literature-review`  
**Purpose:** preserve primary sources and short relevance notes incrementally during the cross-domain EAGE literature review so useful findings survive even if a later synthesis run fails.

## Contribution protocol

Each research pass should append newly verified sources as it finds them rather than waiting until the end of the run. Prefer primary papers, official proceedings, authoritative project documentation, or publisher records. Do not remove another pass's entries unless correcting a demonstrable error.

For each source record:

```text
Domain:
Citation:
Primary URL / DOI:
Problem addressed:
Why relevant to EAGE:
Candidate transferable method / metric:
Important assumptions or limits:
Novelty-pressure note, if any:
Reviewed by:
```

Domain-specific synthesis belongs in separate review artifacts. This file is the durable shared bibliography and evidence ledger.

---

## Sources

### Process systems — causal graphs, fault propagation, and probabilistic diagnosis

Domain: Process systems engineering / signed directed graphs  
Citation: Iri, M., Aoki, K., O'Shima, E., & Matsuyama, H. (1980). *A graphical approach to cause and effect analysis of chemical processing systems*. Chemical Engineering Science, 35(12), 2379–2388.  
Primary URL / DOI: https://doi.org/10.1016/0009-2509(80)85051-2  
Problem addressed: Represent process-variable cause/effect relations as a signed directed graph and infer plausible causes and propagation paths from observed deviation signs.  
Why relevant to EAGE: Provides an early explicit graph-based formulation of backward causal diagnosis and forward disturbance propagation over a process network.  
Candidate transferable method / metric: Given observed downstream anomalies, enumerate sign-consistent upstream explanatory paths; distinguish likely fault-origin regions from merely affected nodes.  
Important assumptions or limits: Qualitative sign abstraction discards magnitude and timing; graph reachability/consistency is not causal identification from observational traces and may produce multiple plausible explanations.  
Novelty-pressure note, if any: Graph-based propagation and root-cause reasoning are mature ideas; EAGE should not claim novelty for treating workflow failures as propagating through a directed network.  
Reviewed by: process-systems pass

Domain: Process systems engineering / online fault diagnosis  
Citation: Chang, C.-C., & Yu, C.-C. (1990). *On-line fault diagnosis using the signed directed graph*. Industrial & Engineering Chemistry Research, 29(7), 1290–1299.  
Primary URL / DOI: https://doi.org/10.1021/ie00103a031  
Problem addressed: Use signed process-graph structure for online fault diagnosis as process measurements deviate from normal operation.  
Why relevant to EAGE: Shows how a static causal representation can be combined with realized runtime observations for diagnosis rather than merely describing possible topology.  
Candidate transferable method / metric: Runtime anomaly pattern → candidate upstream cause/path set, with diagnosis updated as additional observations arrive.  
Important assumptions or limits: Depends on a credible signed causal process model and qualitative deviation mapping; agentic semantic outcomes are not naturally scalar signed deviations.  
Novelty-pressure note, if any: Static graph + runtime evidence for online diagnosis is long-established prior art.  
Reviewed by: process-systems pass

Domain: Process systems engineering / sensor placement  
Citation: Bhushan, M., & Rengaswamy, R. (2000). *Design of Sensor Network Based on the Signed Directed Graph of the Process for Efficient Fault Diagnosis*. Industrial & Engineering Chemistry Research, 39(4), 999–1019.  
Primary URL / DOI: https://doi.org/10.1021/ie990383d  
Problem addressed: Select sensor locations using signed-process-graph observability and diagnostic resolution so faults can be distinguished efficiently.  
Why relevant to EAGE: Closely parallels evaluator/instrumentation placement: not every internal state must be observed if measurement locations are chosen to maximize diagnosability.  
Candidate transferable method / metric: Graph observability and fault-resolution criteria for selecting evidence/evaluator placement under cost constraints.  
Important assumptions or limits: Assumes a known process graph and predefined fault set; a GIWRI evaluator changes computation/cost and can itself fail, unlike a passive sensor.  
Novelty-pressure note, if any: Optimizing observation placement for diagnosis has direct mature precedent; EAGE evaluator-placement work should distinguish active evaluation from passive sensing.  
Reviewed by: process-systems pass

Domain: Process systems engineering / signed directed graph construction  
Citation: Maurya, M. R., Rengaswamy, R., & Venkatasubramanian, V. (2003). *A Systematic Framework for the Development and Analysis of Signed Digraphs for Chemical Processes. 1. Algorithms and Analysis*. Industrial & Engineering Chemistry Research, 42(20), 4789–4810.  
Primary URL / DOI: https://doi.org/10.1021/ie020644a  
Problem addressed: Systematically derive and analyze signed digraphs from process models, including elimination of spurious solutions and treatment of inverse/compensatory responses.  
Why relevant to EAGE: Demonstrates that useful graph-level causal diagnosis depends on a disciplined correspondence between graph abstractions and underlying execution/process semantics.  
Candidate transferable method / metric: Treat graph-derived causal explanations as constrained hypotheses; validate paths against richer semantic/observational constraints to reduce spurious attribution.  
Important assumptions or limits: Relies on process equations and qualitative local monotonic relationships unavailable for many agent nodes; direct transfer of sign algebra is weak.  
Novelty-pressure note, if any: Strong warning against naïve graph-topological causality: path existence alone is not sufficient diagnosis.  
Reviewed by: process-systems pass

Domain: Process systems engineering / control loops and plant-wide propagation  
Citation: Maurya, M. R., Rengaswamy, R., & Venkatasubramanian, V. (2003). *A Systematic Framework for the Development and Analysis of Signed Digraphs for Chemical Processes. 2. Control Loops and Flowsheet Analysis*. Industrial & Engineering Chemistry Research, 42(20), 4811–4827.  
Primary URL / DOI: https://doi.org/10.1021/ie0206453  
Problem addressed: Extend signed-digraph analysis to feedback control loops and complete process flowsheets.  
Why relevant to EAGE: Directly relevant to bounded agent/evaluator recurrence: feedback changes observable propagation and can mask, reverse, or compensate for upstream disturbances.  
Candidate transferable method / metric: Analyze loop-mediated fault masking/amplification and distinguish local recovery from apparent downstream normality.  
Important assumptions or limits: Chemical feedback dynamics are continuous and equation-governed; agentic loops are discrete, history-dependent, and may intentionally transform semantics rather than regulate a scalar state.  
Novelty-pressure note, if any: Feedback-aware fault propagation is established; EAGE's opportunity is adapting such reasoning to discrete stochastic semantic workflows.  
Reviewed by: process-systems pass

Domain: Process systems engineering / probabilistic signed directed graphs  
Citation: Yang, F., Xiao, D., & Shah, S. L. (2014). *A Multilogic Probabilistic Signed Directed Graph Fault Diagnosis Approach Based on Bayesian Inference*. Industrial & Engineering Chemistry Research, 53(23), 9792–9804.  
Primary URL / DOI: https://doi.org/10.1021/ie403608a  
Problem addressed: Reduce spurious diagnoses from conventional SDGs by representing richer logic and ranking candidate faults with Bayesian inference using malfunction frequencies and observed deviations.  
Why relevant to EAGE: Suggests a transition from binary graph reachability to uncertainty-ranked causal hypotheses informed by historical execution frequencies.  
Candidate transferable method / metric: Posterior ranking of candidate fault-origin nodes/paths conditioned on observed downstream failures and historical fault frequencies.  
Important assumptions or limits: Posterior quality depends on model structure and prior/calibration quality; Bayesian ranking over a hand-specified graph does not establish causal effects of graph interventions.  
Novelty-pressure note, if any: Probabilistic ranking of graph-based root causes is established prior art; EAGE should focus on agent-workflow evidence and interventions rather than novelty in Bayesian diagnosis itself.  
Reviewed by: process-systems pass

Domain: Process systems engineering / dynamic Bayesian networks  
Citation: Amin, M. T., Imtiaz, S., & Khan, F. (2019). *Fault detection and pathway analysis using a dynamic Bayesian network*. Chemical Engineering Science, 195, 777–790.  
Primary URL / DOI: https://doi.org/10.1016/j.ces.2018.10.024  
Problem addressed: Detect process faults, infer root causes, and identify fault-propagation pathways using temporal Bayesian-network inference over monitored process data.  
Why relevant to EAGE: Closely matches the goal of learning probabilistic propagation/pathway models from longitudinal runtime evidence while retaining explicit graph structure.  
Candidate transferable method / metric: Time-indexed conditional fault/path probabilities; smoothing/backward inference for likely origin given later observations; propagation-path posterior probability.  
Important assumptions or limits: DBN structure/conditional-independence assumptions and time discretization can be badly violated by agent workflows; repeated activations and variable-duration nodes do not map cleanly to uniform process time slices.  
Novelty-pressure note, if any: Probabilistic temporal root-cause/pathway analysis is mature; EAGE novelty must lie in its execution/evidence model and treatment of heterogeneous agent graphs, not DBNs per se.  
Reviewed by: process-systems pass

Domain: Process systems engineering / causal-network decomposition  
Citation: Paredes, R., Rato, T. J., & Reis, M. S. (2023). *Causal network inference and functional decomposition for decentralized statistical process monitoring: Detection and diagnosis*. Chemical Engineering Science, 267, 118338.  
Primary URL / DOI: https://doi.org/10.1016/j.ces.2022.118338  
Problem addressed: Infer a causal network from normal process data, decompose it into strongly connected functional communities, and monitor both intra-community and inter-community causal structure for fault detection/diagnosis.  
Why relevant to EAGE: Highly relevant to hierarchical graph analysis and decomposition: local monitoring can improve sensitivity, but inter-partition causal context must be preserved to avoid blind spots.  
Candidate transferable method / metric: Community-level monitoring plus Markov-blanket/context overlap; micro- vs macro-causality; compare local and global diagnostic sensitivity.  
Important assumptions or limits: Their communities partition process variables, not executable work; inferred Granger/association direction is not automatically interventionally causal. Multiple-testing corrections and high-dimensional community counts can reduce sensitivity.  
Novelty-pressure note, if any: Causal-network-based functional decomposition for diagnosis is direct adjacent prior art to EAGE partition-aware analysis, though not to agent activation routing itself.  
Reviewed by: process-systems pass

Domain: Process systems engineering / disturbance-causality change  
Citation: *Data-driven root cause diagnosis of process disturbances by exploring causality change among variables* (2023). Journal of Process Control.  
Primary URL / DOI: publisher record: https://www.sciencedirect.com/science/article/pii/S095915242300149X  
Problem addressed: Compare Granger-causal relationships before and after a disturbance, filtering ordinary background causality to isolate disturbance-related causal changes and propagation paths.  
Why relevant to EAGE: Suggests comparing causal/transition dependence between baseline and failure/treatment cohorts rather than interpreting all observed dependencies as failure mechanisms.  
Candidate transferable method / metric: Edge-dependence change statistic between control and perturbed cohorts; compact fault-specific propagation subgraph.  
Important assumptions or limits: Granger causality is predictive temporal precedence, not interventionally identified causality; stationarity/sample-size requirements may fail under evolving workflow definitions.  
Novelty-pressure note, if any: Differential causal-network analysis across normal/fault conditions is established; controlled EAGE treatments could provide stronger intervention semantics than observational disturbance data.  
Reviewed by: process-systems pass

Domain: Process safety / fault trees and Bayesian networks  
Citation: Khakzad, N., Khan, F., & Amyotte, P. (2011). *Safety analysis in process facilities: Comparison of fault tree and Bayesian network approaches*. Reliability Engineering & System Safety, 96(8), 925–932.  
Primary URL / DOI: https://doi.org/10.1016/j.ress.2011.03.012  
Problem addressed: Compare static fault-tree analysis with Bayesian networks capable of dependent events, multistate variables, uncertainty, and posterior probability updating.  
Why relevant to EAGE: Provides a mature contrast between combinatorial failure logic and probabilistic dependency models, useful for reasoning about rare recovery/failure regions with sparse observations.  
Candidate transferable method / metric: Map declared failure logic into a probabilistic model; update failure/recovery importance as evidence accumulates rather than treating branch probabilities as fixed.  
Important assumptions or limits: BN structure and conditional probabilities may be expert-specified and sparse-event estimates fragile; updating belief after evidence is not the same as learning treatment effects.  
Novelty-pressure note, if any: Translating logical failure structures into probabilistic dependency models is established reliability practice.  
Reviewed by: process-systems pass

Domain: Process safety / dynamic bow-tie and Bayesian networks  
Citation: Khakzad, N., Khan, F., & Amyotte, P. (2013). *Dynamic safety analysis of process systems by mapping bow-tie into Bayesian network*. Process Safety and Environmental Protection, 91(1–2), 46–53.  
Primary URL / DOI: https://doi.org/10.1016/j.psep.2012.01.005  
Problem addressed: Overcome static bow-tie/fault-tree/event-tree limitations by translating cause–barrier–consequence structure into a Bayesian network whose probabilities can incorporate changing evidence and dependencies.  
Why relevant to EAGE: Recovery/evaluator branches resemble barriers in that their value lies in changing downstream consequence probability; their effectiveness should be measured conditionally rather than only by traversal frequency.  
Candidate transferable method / metric: Conditional barrier/recovery effectiveness and posterior terminal-failure probability given upstream fault class and recovery traversal.  
Important assumptions or limits: Safety barriers and accidents are much more semantically constrained than arbitrary workflow nodes; static BN updating can be misused as a substitute for true temporal dynamics.  
Novelty-pressure note, if any: Conditional effectiveness of recovery/barrier structures is strong prior art; EAGE can transfer the question while using richer activation-level experimental evidence.  
Reviewed by: process-systems pass

Domain: Process safety / automated HAZOP  
Citation: Vaidhyanathan, R., & Venkatasubramanian, V. (1995). *Digraph-based models for automated HAZOP analysis*. Reliability Engineering & System Safety, 50(1), 33–49.  
Primary URL / DOI: https://doi.org/10.1016/0951-8320(95)00052-4  
Problem addressed: Automate systematic hazard/deviation analysis using reusable process-unit digraph models and graph-based reasoning over flowsheets.  
Why relevant to EAGE: Shows how a declared process graph can support systematic counterfactual/deviation enumeration rather than relying solely on organically observed failures.  
Candidate transferable method / metric: Enumerate graph-local deviation/fault scenarios and predicted downstream consequences to design targeted fault campaigns.  
Important assumptions or limits: HAZOP guide-word deviations rely on well-defined physical process variables; arbitrary agent outputs lack a universal deviation vocabulary. Completeness remains bounded by the process model and hazard ontology.  
Novelty-pressure note, if any: Systematic graph-driven failure scenario enumeration is mature safety-engineering prior art.  
Reviewed by: process-systems pass

