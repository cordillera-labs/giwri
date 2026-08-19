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

### Process systems — hybrid monitoring, temporal models, and simulation/digital-twin calibration

Domain: Process systems engineering / dynamic Bayesian network monitoring  
Citation: Yu, J. (2013). *Dynamic Bayesian Network Based Networked Process Monitoring for Fault Propagation Identification and Root Cause Diagnosis of Complex Dynamic Processes*. IFAC Proceedings Volumes, 46(32), 678–683.  
Primary URL / DOI: https://doi.org/10.3182/20131218-3-IN-2045.00114  
Problem addressed: Combine process-network structure derived from flowsheet knowledge with conditional distributions learned from historical data for fault detection, pathway isolation, and root-cause diagnosis.  
Why relevant to EAGE: A direct example of hybridizing declared structural knowledge with empirically learned transition/dependence parameters instead of choosing between a purely authored graph and a purely learned model.  
Candidate transferable method / metric: Preserve the authored workflow graph as structural prior while learning conditional anomaly/failure propagation models from activation histories.  
Important assumptions or limits: Learned conditional distributions depend on stable process structure/cohorts; process variables are densely sampled in time, unlike sparse heterogeneous workflow outcomes.  
Novelty-pressure note, if any: Hybrid prior-structure + learned-probability graph models are established; EAGE should not claim novelty for that general modeling pattern.  
Reviewed by: process-systems pass

Domain: Process systems engineering / HMM–Bayesian hybrid FDD  
Citation: *Dynamic process fault detection and diagnosis based on a combined approach of hidden Markov and Bayesian network model* (2019). Chemical Engineering Science, 201, 82–96.  
Primary URL / DOI: https://doi.org/10.1016/j.ces.2019.01.060  
Problem addressed: Detect changing process state from historical dynamics with a Hidden Markov Model and diagnose likely fault causes using a Bayesian network.  
Why relevant to EAGE: Separates **state/anomaly detection** from **causal diagnosis**, a useful architectural warning against asking one graph metric to perform both jobs.  
Candidate transferable method / metric: Distinct anomaly-state model plus posterior causal-diagnosis layer; preserve raw outcome sequences so both can be recomputed.  
Important assumptions or limits: Finite latent-state Markov assumptions may poorly fit adaptive agents and long-context dependence; BN diagnosis remains model-dependent.  
Novelty-pressure note, if any: Hybrid temporal-state detection plus probabilistic root-cause diagnosis is established prior art.  
Reviewed by: process-systems pass

Domain: Process systems engineering / hybrid qualitative-statistical diagnosis  
Citation: *Fault Diagnosis Using the Hybrid Method of Signed Digraph and Partial Least Squares with Time Delay: The Pulp Mill Process* (2006). Industrial & Engineering Chemistry Research.  
Primary URL / DOI: https://doi.org/10.1021/ie060793j  
Problem addressed: Improve signed-digraph fault diagnosis by combining qualitative causal structure with statistical information and explicit propagation time delay.  
Why relevant to EAGE: Reinforces that causal topology alone is insufficient; latency/order information can disambiguate propagating failures and should be retained as evidence.  
Candidate transferable method / metric: Condition candidate propagation explanations on observed activation timing and plausible dependency delay rather than topology alone.  
Important assumptions or limits: Physical open-loop response delays are much more stable than LLM/API workflow latencies; timing correlation can be heavily confounded by queues and resource contention.  
Novelty-pressure note, if any: Combining graph structure, statistics, and time delay for diagnosis is established.  
Reviewed by: process-systems pass

Domain: Process systems engineering / hybrid PCA–Bayesian diagnosis  
Citation: *Process system fault detection and diagnosis using a hybrid technique* (2018). Chemical Engineering Science, 189, 191–211.  
Primary URL / DOI: https://doi.org/10.1016/j.ces.2018.05.045  
Problem addressed: Combine statistical anomaly detection (PCA/T² and contribution information) with Bayesian-network evidence updating to improve fault localization.  
Why relevant to EAGE: Supports an analysis-layer pattern in which generic execution telemetry first flags unusual behavior, after which structured graph/provenance evidence performs attribution.  
Candidate transferable method / metric: Two-stage detection → attribution pipeline; do not force diagnostic causality into the execution kernel.  
Important assumptions or limits: PCA assumptions and continuous multivariate measurements are poor direct matches to mixed categorical/semantic agent outcomes.  
Novelty-pressure note, if any: Hybrid detection/diagnosis is mature; the transferable value is separation of concerns.  
Reviewed by: process-systems pass

Domain: Process systems engineering / hybrid model-based monitoring  
Citation: Aghaee, M., Krau, S., Tamer, I. M., & Budman, H. (2024). *Unsupervised Hybrid Models Integrating Deep Autoencoders and Process Controllers’ Models for Enhanced Process Monitoring and Fault Detection*. Industrial & Engineering Chemistry Research, 63(33), 14748–14760.  
Primary URL / DOI: https://doi.org/10.1021/acs.iecr.4c01980  
Problem addressed: Improve fault monitoring by fusing learned representations with exactly known controller equations instead of training a larger black-box model alone.  
Why relevant to EAGE: Strong analogy for retaining declared workflow/control semantics as known structure while learning only the uncertain behavioral components from empirical histories.  
Candidate transferable method / metric: Hybrid simulator/monitor whose deterministic graph/control semantics are fixed and whose stochastic node/outcome distributions are learned.  
Important assumptions or limits: Known controller equations are far richer mechanistic knowledge than GIWRI usually has for arbitrary actions; neural-model gains in these physical benchmarks do not establish usefulness for agent graphs.  
Novelty-pressure note, if any: Hybrid mechanistic/data-driven modeling is established; EAGE’s novelty should not rest on combining authored structure and learned components.  
Reviewed by: process-systems pass

Domain: Process systems engineering / fault prognosis  
Citation: *Process Fault Prognosis Using Hidden Markov Model–Bayesian Networks Hybrid Model* (2019). Industrial & Engineering Chemistry Research, 58(27), 12041–12053.  
Primary URL / DOI: https://doi.org/10.1021/acs.iecr.9b00524  
Problem addressed: Use historical state likelihoods to predict likely future fault state and Bayesian evidence to isolate root cause.  
Why relevant to EAGE: Offers a mature analogue for moving from retrospective graph diagnosis toward probabilistic warnings about likely downstream failure/recovery outcomes.  
Candidate transferable method / metric: Calibrated probability of terminal/recovery outcome conditioned on current realized frontier and recent activation history.  
Important assumptions or limits: Markov state abstraction and predefined fault classes are restrictive; predictive accuracy is workload/cohort dependent and should not silently become control authority.  
Novelty-pressure note, if any: Fault prognosis from historical process state is established; EAGE must distinguish empirical agent-graph cohorts and decision authority.  
Reviewed by: process-systems pass

Domain: Process systems engineering / anticipatory model-based alarms  
Citation: *Hybrid Model-Based Framework for Alarm Anticipation* (2014). Industrial & Engineering Chemistry Research, 53(13), 5182–5193.  
Primary URL / DOI: https://doi.org/10.1021/ie4014953  
Problem addressed: Use dynamic process models to forecast impending threshold/alarm conditions and provide operators earlier warning.  
Why relevant to EAGE: Suggests later analytical tooling can forecast likely graph failures or budget exhaustion from partial runtime evidence without changing authoritative execution semantics.  
Candidate transferable method / metric: Time/probability-to-likely-failure or recurrence-budget exhaustion from current frontier.  
Important assumptions or limits: Continuous deterministic short-horizon predictions are easier than forecasting semantic LLM outcomes; such predictions must carry uncertainty and model provenance.  
Novelty-pressure note, if any: Model-based anticipatory warning is established process-control practice.  
Reviewed by: process-systems pass

Domain: Process systems engineering / active fault-tolerant control  
Citation: *Integrated Data-Driven Process Monitoring and Explicit Fault-Tolerant Multiparametric Control* (2020). Industrial & Engineering Chemistry Research.  
Primary URL / DOI: https://doi.org/10.1021/acs.iecr.9b04226  
Problem addressed: Couple machine-learning process monitoring to an explicit model-predictive fault-tolerant controller that changes control action after detected faults.  
Why relevant to EAGE: Clarifies an important boundary: diagnosis/recommendation and automatic adaptation are different authorities. EAGE may recommend a graph change; GIWRI should not silently mutate historical/control structure because an analyzer predicts improvement.  
Candidate transferable method / metric: Explicit treatment/policy layer consuming diagnostic evidence, with adaptation recorded as a new policy/definition rather than hidden scheduler behavior.  
Important assumptions or limits: Process-control objectives and admissible control actions are pre-specified and mathematically constrained; agent workflow redesign is much less bounded.  
Novelty-pressure note, if any: Closed-loop monitor→controller adaptation is mature; EAGE should emphasize explicit revision/treatment provenance rather than claiming closed-loop optimization itself as new.  
Reviewed by: process-systems pass

Domain: Process systems engineering / nonstationary monitoring  
Citation: *Incipient Fault Detection for Complex Industrial Processes with Stationary and Nonstationary Hybrid Characteristics* (2018). Industrial & Engineering Chemistry Research, 57(14), 5045–5057.  
Primary URL / DOI: https://doi.org/10.1021/acs.iecr.8b00233  
Problem addressed: Detect subtle abnormal behavior when normal process distributions themselves have time-varying mean/variance and mixed stationary/nonstationary components.  
Why relevant to EAGE: Direct warning for longitudinal EAGE analysis: model/provider/tool/workload drift can masquerade as workflow-architecture effects or hide real regressions.  
Candidate transferable method / metric: Explicit stationarity/drift diagnostics and cohort stratification before pooling historical graph evidence.  
Important assumptions or limits: The proposed decomposition is specific to continuous industrial variables; the transferable lesson is the nonstationarity problem, not the exact algorithm.  
Novelty-pressure note, if any: Monitoring under nonstationarity is established; EAGE must treat model/tool/version epoch as first-class analytical context.  
Reviewed by: process-systems pass

Domain: Process systems engineering / digital twins and online learning  
Citation: Rebello, C. M., & Nogueira, I. B. R. (2025). *Digital twins in chemical engineering: An integrated framework for identification, implementation, online learning, and uncertainty assessment*. Computers & Chemical Engineering, 200, 109178.  
Primary URL / DOI: https://doi.org/10.1016/j.compchemeng.2025.109178  
Problem addressed: Build adaptive process digital twins that combine identification, online/transfer learning, Bayesian inference, Monte Carlo uncertainty analysis, and model reduction while tracking divergence between model and physical system.  
Why relevant to EAGE: Strong support for treating a future GIWRI graph simulator as a **calibrated, versioned, uncertainty-bearing analytical model**, not an authoritative replay of reality.  
Candidate transferable method / metric: Simulator calibration error, prediction interval/uncertainty, online recalibration by cohort, and explicit model-version provenance.  
Important assumptions or limits: A physical process offers continuous state and mechanistic constraints absent from heterogeneous agent workflows. Online learning can also create a moving target that complicates reproducible experiments.  
Novelty-pressure note, if any: Adaptive digital twins with uncertainty assessment are established; EAGE’s distinctive question is how to build such models from immutable agent-graph execution evidence.  
Reviewed by: process-systems pass

### Supporting methods — reliability importance, queueing, and rare-event estimation

Domain: Reliability engineering / component and fault-tree importance  
Citation: Barlow, R. E., & Proschan, F. (1975). *Importance of system components and fault tree events*. Stochastic Processes and their Applications, 3(2), 153–173.  
Primary URL / DOI: https://doi.org/10.1016/0304-4149(75)90013-7  
Problem addressed: Define component and basic-event importance measures for coherent systems/fault trees, including extensions to minimal cut sets and repairable systems.  
Why relevant to EAGE: Direct prior art for ranking graph elements by contribution to a system-level reliability objective rather than by raw failure frequency or traversal count.  
Candidate transferable method / metric: Define explicit graph-element importance estimands such as change in terminal success probability under a controlled change to one node/recovery mechanism.  
Important assumptions or limits: Classical coherent-system models assume monotone binary component behavior and often independence; agentic nodes are multistate, dependent, adaptive, and can have beneficial negative outcomes. Importance is objective-specific and should not become one universal node score.  
Novelty-pressure note, if any: Reliability importance is mature prior art. EAGE should distinguish its activation-level evidence, heterogeneous outcomes, and experimental interventions rather than claim novelty for “importance of a graph node.”  
Reviewed by: methods pass

Domain: Reliability engineering / lifetime-based importance  
Citation: Natvig, B. (1979). *A suggestion of a new measure of importance of system components*. Stochastic Processes and their Applications, 9(3), 319–330.  
Primary URL / DOI: https://doi.org/10.1016/0304-4149(79)90009-9  
Problem addressed: Define component importance in terms of expected reduction in remaining system lifetime caused by component failure, contrasting it with earlier criticality-style measures.  
Why relevant to EAGE: Demonstrates that “importance” depends on the system-level estimand: probability of terminal failure, expected lifetime/downtime, latency, cost, and quality can rank the same graph element differently.  
Candidate transferable method / metric: Maintain a vector/family of graph importance measures tied to explicit objectives—e.g., marginal terminal-success effect, marginal latency effect, marginal cost effect, and recovery-time effect.  
Important assumptions or limits: Developed for coherent reliability systems with component lifetime models, not stochastic semantic workflows; direct formulas generally do not transfer.  
Novelty-pressure note, if any: EAGE should avoid presenting one scalar “graph importance” as generally meaningful without naming the counterfactual and objective.  
Reviewed by: methods pass

Domain: Operations research / fork-join queueing  
Citation: Nelson, R. D., & Tantawi, A. N. (1988). *Approximate Analysis of Fork/Join Synchronization in Parallel Queues*. IEEE Transactions on Computers, 37(6), 739–743.  
Primary URL / DOI: https://doi.org/10.1109/12.2213  
Problem addressed: Approximate mean response time of homogeneous fork/join systems and characterize synchronization delay as fan-out width grows.  
Why relevant to EAGE: A direct mathematical analogue for wide graph fan-out under bounded workers where completion waits for a join; parallelism does not make branch latency disappear, and stragglers/synchronization can dominate end-to-end latency.  
Candidate transferable method / metric: Separate service-time, queue-time, and join/synchronization-delay contributions; model p95/p99 gather latency as a function of fan-out width and Servitor capacity.  
Important assumptions or limits: Classical models use homogeneous servers and tractable arrival/service assumptions; GIWRI workloads are heterogeneous, resource-constrained, dynamically routed, and may use partial/early joins. Use queueing results as baselines or simulator checks, not exact predictions.  
Novelty-pressure note, if any: Fork/join latency is a mature OR problem; EAGE’s opportunity is empirical characterization of heterogeneous agent graphs and measured scheduler/resource cohorts.  
Reviewed by: methods pass

Domain: Reliability engineering / rare-event simulation  
Citation: Au, S.-K., & Beck, J. L. (2001). *Estimation of small failure probabilities in high dimensions by subset simulation*. Probabilistic Engineering Mechanics, 16(4), 263–277.  
Primary URL / DOI: https://doi.org/10.1016/S0266-8920(01)00019-4  
Problem addressed: Estimate very small failure probabilities by decomposing a rare event into a sequence of less-rare conditional events sampled efficiently.  
Why relevant to EAGE: Rare recovery/failure paths may be too uncommon to characterize through ordinary production traces. A staged rare-event campaign can deliberately steer toward increasingly failure-prone states while preserving conditional probabilities.  
Candidate transferable method / metric: Intermediate failure-severity thresholds; estimate rare terminal-failure probability as a product of conditional transition probabilities; allocate experimental budget toward informative near-failure trajectories.  
Important assumptions or limits: Classical subset simulation relies on a scalar performance/limit-state function and Markov-chain sampling conditioned on nested events. Agentic semantic failures may not admit a stable scalar severity order, and adaptive interventions change the data-generating process.  
Novelty-pressure note, if any: Rare-event probability estimation through staged conditional sampling is established; EAGE should treat its transfer as an experimental method, not a new statistical invention.  
Reviewed by: methods pass

Domain: Operations research / multilevel splitting  
Citation: Glasserman, P., Heidelberger, P., Shahabuddin, P., & Zajic, T. (1999). *Multilevel Splitting for Estimating Rare Event Probabilities*. Operations Research, 47(4), 585–600.  
Primary URL / DOI: https://doi.org/10.1287/opre.47.4.585  
Problem addressed: Estimate rare-event probabilities efficiently by replicating promising paths at intermediate thresholds while controlling computational effort.  
Why relevant to EAGE: Suggests an EAGE fault-campaign design that branches/replicates executions which enter diagnostically interesting near-failure regions instead of spending equal budget on overwhelmingly ordinary paths.  
Candidate transferable method / metric: Adaptive experimental replication around rare graph frontiers; report conditional selection probabilities and weights so enriched failure samples are not mistaken for organic incidence.  
Important assumptions or limits: Splitting creates deliberately dependent descendants sharing an upstream trajectory. Naïvely treating those descendants as IID observations badly understates uncertainty—the exact dependence problem EAGE mapped activations can exhibit.  
Novelty-pressure note, if any: Selective replication of rare trajectories is mature; EAGE’s key requirement is provenance/weighting that keeps enriched samples analytically distinct from natural executions.  
Reviewed by: methods pass
