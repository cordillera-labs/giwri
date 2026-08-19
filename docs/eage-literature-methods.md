# EAGE supporting-methods literature review

**Status:** domain synthesis for cross-domain EAGE review  
**Scope:** reliability importance, repairable systems, queueing/fork-join models, rare-event simulation, design of experiments, sensitivity analysis, adaptive/sequential inference, interference/dependence, variance reduction, stochastic simulation metamodeling, and system identification.

## Purpose

Empirical Agentic Graph Engineering (EAGE) needs more than execution telemetry. It needs experimental methods that answer questions such as:

- Which retry, recovery edge, evaluator, or branch materially improves terminal outcomes?
- How much fan-out is worth its latency and cost?
- Which graph-policy parameters interact?
- How should rare failures be studied without waiting for enough organic failures to occur?
- How can graph variants be compared efficiently under stochastic execution?
- When do mapped activations constitute independent observations, and when are they clustered or mutually interfering?
- How should a simulator learned from historical graph evidence be calibrated, validated, and assigned uncertainty?

This review looks for transferable methods rather than a unified borrowed theory. The main conclusion is that EAGE should use a **portfolio of explicit estimands and experimental designs**, because reliability, latency, cost, quality, and recovery importance are different questions and because agentic graph observations are frequently hierarchical, adaptive, nonstationary, and dependent.

## Executive findings

1. **There is no single meaningful graph-importance score.** Reliability engineering already distinguishes several notions of component importance. EAGE should state the counterfactual and objective: marginal terminal-success effect, marginal expected latency, marginal cost, recovery-time effect, quality effect, or another explicit estimand.
2. **Fan-out is a fork/join queueing problem as well as a sampling problem.** Wide fan-out can improve the chance of a good result while increasing queueing, synchronization, and straggler latency under bounded workers. EAGE must measure queue and gather delays separately from node service time.
3. **Rare paths require deliberate sampling.** Subset simulation and multilevel splitting show how to spend experimental budget near rare failures. But splitting creates dependent descendants and changes incidence. Selection probabilities, weights, and shared ancestry must therefore remain explicit.
4. **Fractional/factorial designs are useful for graph-policy screening, but interactions matter.** Retry count, fan-out, evaluator placement, evidence reuse, model tier, and concurrency may interact strongly. Cheap screening designs should be followed by targeted interaction/response-surface experiments rather than interpreted as isolated main effects.
5. **Global sensitivity analysis belongs primarily on calibrated simulators or deliberately randomized campaigns.** Morris and Sobol methods are attractive for graph-policy sensitivity, but standard formulations assume deterministic model evaluations or independent input factors. Stochastic graph executions require replication/noise modeling; dependent policy factors require methods beyond naïve Sobol decomposition.
6. **Adaptive experimentation breaks ordinary estimators.** Bandit-like allocation of compute toward promising graph variants creates dependent, nonstationary data. Sample means and ordinary inverse-propensity estimators can be biased or heavy-tailed; assignment policy/propensity is part of experimental provenance.
7. **Continuous monitoring also changes inference.** If EAGE stops experiments when a running metric looks convincing, fixed-horizon p-values and confidence intervals are not valid without sequential/always-valid methodology.
8. **Mapped activations are often not IID.** They can share an upstream state, partitioning decision, random seed family, scheduler contention, or external effect. Interference and clustered-experiment literature provides a better conceptual model than treating every activation as an independent row.
9. **Common random numbers can make graph comparisons much more efficient—but can also backfire.** Stable workload/fault seeds across control and treatment are valuable matched experimental infrastructure. Their covariance effect must be measured; correlation is an experimental design feature, not a free variance reduction guarantee.
10. **A future EAGE simulator must represent two uncertainties.** Stochastic kriging distinguishes intrinsic simulation noise from uncertainty about the response surface itself. EAGE should similarly distinguish uncertainty in node/workflow outcomes from uncertainty in the learned simulator/model.
11. **System identification contributes a methodological posture more than a direct algorithm.** Model complexity, information content, intended use, and validation must be balanced. An empirically fitted graph model is an approximation conditioned on cohorts and interventions, not the workflow's hidden truth.

---

## 1. Reliability importance: define the estimand before ranking the graph

### Barlow–Proschan and component importance

Barlow and Proschan's 1975 work formalized importance for system components and fault-tree events and extended the idea to minimal cut sets and repairable systems. The central transferable idea is not the specific coherent-system formula. It is that a component can be ranked by **how much it matters to a system-level reliability property**, which is different from how often it fails.

For EAGE, this motivates counterfactual quantities such as:

```text
success importance of recovery edge e
  = P(terminal success | e enabled, matched treatment)
  - P(terminal success | e disabled, matched control)

latency importance of Summon s
  = E[T_terminal | treatment changing s]
  - E[T_terminal | control]

cost importance of retry k
  = incremental expected cost / incremental terminal-success probability
```

These are examples of estimands, not kernel metrics.

**Primary source:** Barlow & Proschan (1975), *Importance of system components and fault tree events*, DOI `10.1016/0304-4149(75)90013-7`.

### Natvig: importance depends on what system consequence matters

Natvig proposed an importance measure based on expected reduction in remaining system lifetime after a component failure. Later repairable-system work develops importance around uptime/downtime and repair behavior. This is a valuable warning for EAGE: two perfectly legitimate importance measures can rank the same graph structures differently because they answer different questions.

A recovery branch might be:

- highly important to terminal success;
- irrelevant to median latency;
- disastrous for p99 cost;
- rarely traversed organically but essential under injected faults.

EAGE should therefore expose an **importance vector / family of estimands**, not one graph-centrality-like scalar.

**Primary source:** Natvig (1979), *A suggestion of a new measure of importance of system components*, DOI `10.1016/0304-4149(79)90009-9`.

### Transfer confidence

**High for the framing, low for direct formulas.** Classical coherent-system assumptions—binary components, monotonicity, independence or specified lifetime models—do not hold generally for agentic graphs. The correct transfer is counterfactual objective-specific importance, estimated from EAGE interventions or appropriately modeled evidence.

---

## 2. Fan-out under bounded workers: fork/join queueing and synchronization cost

Nelson and Tantawi analyzed homogeneous fork/join queues and derived practical response-time approximations. The exact assumptions are too narrow for GIWRI, but the structural lesson is strong:

> fan-out width is not equivalent to parallel speedup when completion waits on a join.

A wide agentic map introduces at least four latency components:

1. time until each mapped activation becomes ready;
2. queue delay waiting for a compatible Servitor/resource;
3. physical execution time;
4. synchronization/gather delay, including straggler effects.

EAGE should preserve enough timestamps to estimate each separately. Otherwise a study may incorrectly blame an agent/model for latency actually caused by queue saturation, or conclude that wider fan-out is cheap because it counts only worker CPU/API time and ignores end-to-end synchronization.

**Primary source:** Nelson & Tantawi (1988), *Approximate Analysis of Fork/Join Synchronization in Parallel Queues*, DOI `10.1109/12.2213`.

### Concrete EAGE fan-out experiment

For matched workload instances, randomize fan-out width among values such as `1, 2, 4, 8, 16`, while holding model/runtime policy and worker ceiling fixed. Measure:

- terminal quality / accepted-result probability;
- total token/API/compute cost;
- queue delay distribution;
- maximum child completion time;
- gather delay;
- end-to-end latency p50/p90/p99;
- fraction of children whose results affect the terminal decision.

Repeat under several Servitor ceilings. This identifies a **quality–cost–latency frontier**, not a universal best width.

### Important dependence

Sibling mapped activations may contend for the same scheduler/resource pool. Their completion times are consequently not independent even if action-level stochasticity is independent. Queueing/resource context belongs in cohort provenance.

---

## 3. Rare failures: subset simulation and multilevel splitting

### Subset simulation

Au and Beck transform a rare-event probability into a product of larger conditional probabilities by introducing intermediate failure thresholds. This is attractive for EAGE when a terminal catastrophe, pathological recurrence, or recovery failure is too rare to estimate from ordinary runs.

Potential EAGE adaptation:

```text
ordinary state
  -> elevated-risk state
  -> severe precursor state
  -> near-terminal failure
  -> rare terminal failure
```

Experiments can deliberately sample/condition at intermediate states, estimating conditional probabilities along the chain.

**Primary source:** Au & Beck (2001), *Estimation of small failure probabilities in high dimensions by subset simulation*, DOI `10.1016/S0266-8920(01)00019-4`.

### Multilevel splitting

Glasserman, Heidelberger, Shahabuddin, and Zajic study splitting trajectories that reach increasingly informative thresholds. This is particularly suggestive for a graph engine: when a run reaches a rare but diagnostically valuable frontier, EAGE could fork several controlled continuations instead of discarding the state after one sample.

**Primary source:** Glasserman et al. (1999), *Multilevel Splitting for Estimating Rare Event Probabilities*, Operations Research 47(4), 585–600, DOI `10.1287/opre.47.4.585`.

### Critical statistical warning: the descendants are dependent

A split experiment intentionally creates descendants with shared history. Treating the resulting child activations or continuations as IID observations will understate uncertainty and can badly distort causal conclusions.

The evidence hierarchy must preserve at least:

```text
fault campaign / rare-event design
  -> source graph instance / trajectory
    -> selected frontier
      -> split/expansion event
        -> descendant continuation / mapped activation
```

The analysis must also preserve the sampling/selection probability or weighting scheme, because an enriched rare-event corpus is not an estimate of organic event incidence by simple counting.

### Transfer confidence

**Medium-high as an experiment-design pattern.** The difficult transfer problem is constructing meaningful intermediate severity/precursor functions for semantic agent failures. EAGE should not force every failure into one scalar “distance to failure.” Domain workflows may provide suitable scores or structured outcome states.

---

## 4. Design of experiments: screen broadly, then study interactions and response surfaces

### Plackett–Burman screening

Plackett and Burman developed economical multifactor designs for screening many experimental factors. For EAGE, a similar strategy could cheaply identify which graph-policy dimensions deserve deeper study:

- retry budget;
- recurrence budget;
- fan-out width;
- evaluator presence;
- evaluator ordering;
- prior-failure evidence availability;
- model/runtime tier;
- resource ceiling;
- context/read-scope policy;
- recovery-branch presence.

**Primary source:** Plackett & Burman (1946), *The Design of Optimum Multifactorial Experiments*, Biometrika 33(4), 305–325, DOI `10.1093/biomet/33.4.305`.

**Warning:** screening designs can alias interactions. Agentic graphs plausibly contain strong interactions—for example, fan-out may only help when an evaluator exists, or retries may help only when prior failure evidence is exposed. Main-effect screening should be treated as triage, not a final causal model.

### Box–Wilson sequential response-surface methodology

Box and Wilson developed sequential experimentation for approaching optimum operating conditions by fitting local response surfaces and moving the experiment toward promising regions. This is a useful methodological ancestor for tuning continuous/ordinal graph-policy knobs after broad screening.

**Primary source:** Box & Wilson (1951), *On the Experimental Attainment of Optimum Conditions*, JRSS B 13(1), 1–38, DOI `10.1111/j.2517-6161.1951.tb00067.x`.

For EAGE, a sequential optimization process must remain distinguishable from evidence collection used for confirmatory inference. Once later treatments are chosen because earlier outcomes looked promising, the dataset is adaptive.

### Practical staged design

A reasonable EAGE pattern is:

1. **screen** many graph-policy factors with a randomized fractional/factorial design;
2. **identify interactions** suggested by graph semantics and screening residuals;
3. **refine** a few quantitative knobs using response-surface or targeted factorial designs;
4. **confirm** shortlisted variants on fresh held-out workload blocks / model-version cohorts;
5. preserve all allocation policies and stopping rules.

This avoids exhaustive Cartesian graph search while keeping exploratory and confirmatory evidence distinct.

---

## 5. Sensitivity analysis: useful, but only after defining the stochastic object

### Morris elementary-effects screening

Morris proposes randomized one-factor-at-a-time elementary-effect designs for computational experiments. The method is useful for screening high-dimensional models without assuming a simple low-order polynomial or monotonic response.

**Primary source:** Morris (1991), *Factorial Sampling Plans for Preliminary Computational Experiments*, Technometrics 33(2), 161–174, DOI `10.1080/00401706.1991.10484804`.

For a **deterministic EAGE simulator**, Morris screening could identify graph parameters worth deeper study. For real stochastic graph execution, a single elementary-effect observation mixes policy effect with execution noise. Replication, matched randomness, or a stochastic metamodel is needed.

### Sobol global sensitivity indices

Sobol's variance-based indices apportion output variance to individual inputs and interactions and can be estimated by Monte Carlo/quasi-Monte Carlo.

**Primary source:** Sobol (2001), *Global sensitivity indices for nonlinear mathematical models and their Monte Carlo estimates*, Mathematics and Computers in Simulation 55, 271–280, DOI `10.1016/S0378-4754(00)00270-6`.

Potential EAGE outputs include terminal success probability, cost, latency, or simulator-predicted quality. But classical Sobol decomposition relies on a well-defined input distribution and, in its standard form, independent input factors. Graph policies often have structural dependence (`full_context_validator` may imply a different read capability, certain retries may exist only after failure). Treating impossible combinations as independent factors makes the variance decomposition meaningless.

### EAGE recommendation

Use sensitivity analysis primarily for:

- calibrated simulators;
- deliberately designed policy spaces with valid combinations;
- exploratory prioritization.

Do not treat sensitivity indices as causal effects from observational execution history.

---

## 6. Adaptive and sequential experimentation: record the assignment mechanism

### Adaptive allocation changes the statistical problem

Hadad, Hirshberg, Zhan, Wager, and Athey study inference when treatments are assigned adaptively, including bandit-like designs. They show why ordinary sample means and common inverse-propensity approaches can be biased or heavy-tailed under adaptive data collection, and develop adaptive weighting for valid confidence intervals under stated conditions.

**Primary source:** Hadad et al. (2021), *Confidence intervals for policy evaluation in adaptive experiments*, PNAS 118(15):e2014602118, DOI `10.1073/pnas.2014602118`.

This applies directly if EAGE begins allocating more runs to graph variants that appear promising. The treatment assignment probability/policy is then part of the data-generating process.

EAGE provenance for adaptive campaigns should preserve:

```text
campaign identity
round / decision frontier
available treatment set
assignment policy/version
assignment probability or sufficient policy state
observed covariates used for assignment
selected treatment
stopping rule
```

Without this, later off-policy or causal analysis may be impossible or unstable.

### Continuous monitoring / optional stopping

Johari, Koomen, Pekelis, and Walsh show that ordinary fixed-horizon p-values and confidence intervals become unreliable if users continuously monitor an A/B test and choose when to stop. They develop always-valid inference for such settings.

**Primary source:** Johari et al. (2021), *Always Valid Inference: Continuous Monitoring of A/B Tests*, Operations Research 70(3), 1806–1821, DOI `10.1287/opre.2021.2135`.

EAGE is especially vulnerable to “we have enough evidence now” stopping because graph experiments can be expensive. Either:

- precommit a stopping/sample-size rule;
- use a sequentially valid method;
- or label post-hoc continuously monitored analyses as exploratory rather than pretending fixed-horizon guarantees survive.

---

## 7. Interference and clustering: mapped activations are not automatically independent units

### General interference

Aronow and Samii provide a randomization-based framework for causal effects when one unit's treatment can affect another unit's outcome. Their formulation explicitly separates:

1. experimental assignment;
2. an exposure mapping from joint assignments to the exposure a unit actually receives;
3. the estimand.

**Primary source:** Aronow & Samii (2017), *Estimating Average Causal Effects Under General Interference, with Application to a Social Network Experiment*, Annals of Applied Statistics 11(4), 1912–1947, DOI `10.1214/16-AOAS1005`.

This is unusually relevant to EAGE. A mapped activation's outcome may depend on siblings because of:

- shared upstream state;
- shared decomposition/partition result;
- common prompt/evidence context;
- bounded Servitor/resource contention;
- a gather policy that changes whether its result matters;
- shared mutable external effects;
- replicated treatment that changes downstream context.

The traditional “no interference between units” assumption can therefore fail structurally.

### Default hierarchy for analysis

A safe EAGE starting point is:

```text
workflow revision / experiment policy
  -> graph instance (often the treatment-randomization cluster)
    -> expansion instance / partition result
      -> mapped item
        -> activation
          -> Waking / retry
```

If treatment is randomized at the graph-instance level, `N` mapped activations do **not** create `N` independent randomized units. If an intervention is randomized independently per mapped item but siblings interfere, an exposure-aware estimand is needed.

### Practical recommendation

For early EAGE experiments, prefer treatment assignment at a level where interference is easy to reason about—often the whole graph instance or a clearly isolated mapped item—rather than maximizing nominal sample count with correlated child activations.

When within-instance randomization is scientifically valuable, preserve the full assignment vector/exposure mapping and analyze it accordingly.

---

## 8. Variance reduction and matched graph comparisons

### Common random numbers

A classical simulation method compares alternative policies under the same random input streams, creating positive correlation that can reduce the variance of paired differences. Wright and Ramsay also show the important negative result: common random numbers can induce negative correlation and **increase** variance in some systems.

**Primary source:** Wright & Ramsay (1979), *On the Effectiveness of Common Random Numbers*, Management Science 25(7), 649–656, DOI `10.1287/mnsc.25.7.649`.

Nelson and Matejcik later integrate common random numbers into ranking-and-selection/multiple-comparison procedures.

**Primary source:** Nelson & Matejcik (1995), *Using Common Random Numbers for Indifference-Zone Selection and Multiple Comparisons in Simulation*, Management Science 41(12), 1935–1945, DOI `10.1287/mnsc.41.12.1935`.

### EAGE application

Stable keyed randomness in GIWRI fault campaigns naturally supports matched treatment/control comparisons:

```text
same workload identity
same fault-scenario seed / assignment
same exogenous simulated delays/failures
control graph policy vs treatment graph policy
```

For stochastic LLM calls, the external service may not expose reproducible randomness. The matched design can still hold workload, source state, fault injection, and other controllable exogenous randomness common while accepting irreducible model noise.

Preserve a `matched_scenario_id` / campaign-seed provenance dimension. Then estimate whether the induced correlation actually improves precision rather than assuming it will.

---

## 9. Stochastic simulation metamodels: separate intrinsic and model uncertainty

Ankenman, Nelson, and Staum extend kriging to stochastic simulation. Their key distinction is directly transferable:

- **intrinsic uncertainty:** randomness in the simulator/output at a fixed design point;
- **extrinsic / metamodel uncertainty:** uncertainty about the unknown response surface between sampled design points.

**Primary source:** Ankenman, Nelson & Staum (2010), *Stochastic Kriging for Simulation Metamodeling*, Operations Research 58(2), 371–382, DOI `10.1287/opre.1090.0754`.

A future EAGE graph simulator should similarly distinguish:

```text
aleatoric execution variability
  model/tool/network/scheduler/stochastic-node variation

model uncertainty
  uncertainty because historical coverage is sparse,
  graph policy changed, or the surrogate is misspecified
```

A point prediction such as “fan-out 8 will reduce failure by 3%” should be accompanied by uncertainty and calibration evidence, especially when extrapolating to an unseen topology or environment cohort.

### Simulation verification and validation

Sargent's simulation V&V framework distinguishes conceptual-model validity, model verification, operational validity, and data validity. The exact taxonomy can be adapted, but EAGE should adopt the discipline that a simulator must be validated for its **intended use**, not called a digital twin merely because it reproduces some historical averages.

**Primary source:** Sargent (2013), *Verification and validation of simulation models*, Journal of Simulation 7(1), 12–24, DOI `10.1057/jos.2012.20`.

---

## 10. System identification: learned graph models are purpose-conditioned approximations

Ljung describes system identification as building mathematical models from observed input-output data and emphasizes a recurring triangle:

- model complexity;
- information content in the data;
- effective validation.

**Primary source:** Ljung (2010), *Perspectives on system identification*, Annual Reviews in Control 34(1), 1–12, DOI `10.1016/j.arcontrol.2009.12.001`.

This is more valuable to EAGE as a methodological rule than as a request to fit classical linear state-space models to agent workflows.

### EAGE transfer

A graph simulator or predictor should record:

- exact training evidence cohort;
- workflow/entity revisions represented;
- treatment and environment ranges covered;
- model family/version;
- fit criterion;
- held-out validation performance;
- calibration diagnostics;
- intended prediction/intervention scope;
- known unsupported extrapolations.

A model trained on one model-provider epoch or one routing policy should not silently be treated as a valid model of the same conceptual Summon forever.

### Identification is not causal discovery

Predicting output from historical input/output sequences does not by itself identify the effect of changing graph topology. Controlled interventions or stronger causal assumptions remain necessary for claims such as “removing this evaluator causes quality to fall by X.”

---

# Cross-cutting implications for EAGE experimental methodology

## A. Name the unit of assignment, observation, and analysis separately

Every experiment plan should answer three different questions:

```text
What unit receives treatment?
What unit emits observations?
What unit is treated as statistically independent / clustered?
```

Examples:

- graph revision assigned per graph instance; outcomes observed per mapped activation and terminal run; analysis clustered by graph instance;
- fault injected per activation; downstream outcomes observed across descendants; analysis exposure-aware because effects propagate;
- fan-out policy assigned per workload; multiple model samples are child observations but the workload is the matched comparison block.

This distinction should appear in EAGE experiment metadata, not only in prose notebooks.

## B. Record assignment probabilities and stopping rules

If treatment choice adapts to prior outcomes, preserve the assignment policy and probability. If the experiment can stop early based on accumulating evidence, preserve the stopping rule and use sequentially valid inference where confirmatory claims matter.

## C. Preserve dependence-generating ancestry

At minimum, later analytics should be able to reconstruct:

- graph instance;
- expansion/partition instance;
- mapped-item identity;
- parent/frontier identity for split continuations;
- shared workload/scenario identity;
- treatment/fault assignment;
- scheduler/resource cohort.

This is needed for clustered standard errors, hierarchical models, randomization inference, and interference-aware analysis.

## D. Keep matched randomness explicit

A stable fault campaign seed is analytically valuable, not merely reproducibility metadata. It can create matched control/treatment scenarios and reduce comparison variance. Record the matching relation directly so later analysis does not have to infer it from coincident seeds.

## E. Distinguish exploration from confirmation

EAGE is likely to be highly adaptive: metrics reveal promising graph changes, which inspire new experiments. That is productive engineering. It becomes statistically dangerous only when the same adaptively selected evidence is presented as if the treatment, sample size, and hypothesis were fixed beforehand.

A practical evidence label set could distinguish:

- exploratory observation;
- predeclared randomized comparison;
- adaptive/sequential experiment with recorded assignment rule;
- confirmatory holdout replication.

The kernel need not interpret these labels statistically; experiment tooling can attach them as treatment/study metadata.

---

# Concrete preliminary EAGE experiments

## 1. Marginal retry-value experiment

**Question:** For a specific retry-eligible failure class, what does retry 1/2/3 buy?

Design:

- identify eligibility based only on pre-treatment failure evidence;
- randomize retry budget among eligible activations or at graph-instance level;
- preserve assignment probability and failure class;
- outcomes: recovery probability, terminal success, additional latency/cost, downstream quality;
- cluster by source graph instance when multiple eligible activations occur in one run;
- optionally use stable fault seeds to induce matched transient failures.

Do not estimate marginal retry value by comparing organically retried cases with non-retried cases: the routing policy usually confounds the comparison.

## 2. Recovery-branch importance under injected faults

**Question:** Does a recovery branch earn its complexity?

Design:

- use a reproducible fault campaign to create the target failure class;
- randomize recovery branch enabled/disabled across matched graph instances;
- estimate terminal-success difference, recovery latency, cost, and residual failure severity;
- include a no-fault cohort to measure ordinary overhead;
- report both organic traversal frequency and treatment-estimated conditional effectiveness.

A rarely traversed branch may have high conditional importance.

## 3. Fan-out cost–quality–latency frontier

**Question:** How much parallel stochastic sampling is useful?

Design:

- randomized widths across matched workload blocks;
- several worker ceilings;
- preserve child start/end/queue times and gather membership;
- quality outcome from an independent downstream evaluation policy;
- measure terminal success, best-of-k quality, marginal quality gain, token/compute cost, p50/p95/p99 latency, and synchronization delay;
- model workload as a block/cluster; do not treat all children as independent experimental units.

## 4. Factorial graph-policy screen

Candidate factors:

- retries;
- fan-out;
- evaluator stage;
- prior-failure evidence;
- full vs scoped context;
- model tier;
- recurrence budget.

Use a randomized factorial/fractional design on matched workload blocks. Reserve runs to resolve high-priority interactions. Follow screening with a fresh confirmatory design rather than optimizing and testing on the same runs.

## 5. Rare-failure campaign with trajectory splitting

**Question:** How robust is the graph to a terminal failure that naturally occurs in <0.1% of runs?

Design:

- define domain-specific precursor/threshold states;
- split/replicate runs reaching rare informative frontiers;
- persist selection thresholds, selection probabilities/weights, source trajectory and descendant ancestry;
- estimate conditional stage probabilities rather than raw frequencies in the enriched corpus;
- compare with a small ordinary Monte Carlo cohort as a calibration check.

## 6. Simulator calibration experiment

**Question:** Can historical activation evidence predict graph-level outcomes under a changed policy?

Design:

- fit a stochastic metamodel on explicitly bounded definition/environment cohorts;
- hold out graph policies and later time/model epochs;
- evaluate predictive calibration, not just RMSE;
- separate aleatoric output variability from surrogate uncertainty;
- compare predictions made before a graph change with later observed treatment results;
- store simulator/model provenance so historical predictions are immutable even when the model is retrained.

---

# What EAGE should not do

1. **Do not rank nodes by raw failure frequency and call it importance.** Frequently failing cheap nodes may have little terminal impact; rare recovery structures may be crucial.
2. **Do not count mapped activations as IID merely because they have distinct activation IDs.** Identity is not independence.
3. **Do not infer causal graph effects from routing-selected observational cohorts without modeling selection or intervening.**
4. **Do not use organic rare-failure counts as the only evidence for recovery value.** Deliberate rare-event/fault campaigns are often necessary.
5. **Do not report a simulator point estimate without model/cohort provenance and uncertainty.**
6. **Do not continuously monitor fixed-horizon tests and stop when significance appears.**
7. **Do not assume common random numbers always reduce variance.** Measure the induced covariance.
8. **Do not use classical Sobol indices blindly when policy inputs are structurally dependent or impossible in combination.**
9. **Do not let adaptive experimental allocation erase the probability or policy by which treatments were selected.**
10. **Do not collapse exploratory graph search and confirmatory evidence into one statistical claim.**

---

# Implications for GIWRI evidence, not kernel analytics

This methods review does **not** imply that GIWRI's execution kernel should implement reliability importance, queueing theory, causal estimators, Sobol indices, sequential tests, or stochastic kriging.

It does imply that durable evidence should make those analyses possible. The strongest evidence requirements are:

- treatment/campaign identity and exact treatment parameters;
- assignment policy/version and assignment probability where adaptive/randomized;
- graph-instance and expansion ancestry;
- mapped-item and parent-trajectory identity;
- queue-ready/start/end/gather timing;
- resource/Servitor cohort;
- outcome/failure class;
- matched workload/scenario/randomness identity;
- definition/runtime/model/environment epoch;
- simulator/derived-model provenance kept outside authoritative execution facts.

These requirements align with the EAGE principle:

> **Preserve observations; recompute interpretations.**

The statistical method should remain replaceable. The experimental evidence needed to apply a better method later should not be.

---

# Primary-source index

- Barlow, R. E., & Proschan, F. (1975). *Importance of system components and fault tree events*. Stochastic Processes and their Applications 3(2), 153–173. DOI `10.1016/0304-4149(75)90013-7`.
- Natvig, B. (1979). *A suggestion of a new measure of importance of system components*. Stochastic Processes and their Applications 9(3), 319–330. DOI `10.1016/0304-4149(79)90009-9`.
- Nelson, R. D., & Tantawi, A. N. (1988). *Approximate Analysis of Fork/Join Synchronization in Parallel Queues*. IEEE Transactions on Computers 37(6), 739–743. DOI `10.1109/12.2213`.
- Glasserman, P., Heidelberger, P., Shahabuddin, P., & Zajic, T. (1999). *Multilevel Splitting for Estimating Rare Event Probabilities*. Operations Research 47(4), 585–600. DOI `10.1287/opre.47.4.585`.
- Au, S.-K., & Beck, J. L. (2001). *Estimation of small failure probabilities in high dimensions by subset simulation*. Probabilistic Engineering Mechanics 16(4), 263–277. DOI `10.1016/S0266-8920(01)00019-4`.
- Plackett, R. L., & Burman, J. P. (1946). *The Design of Optimum Multifactorial Experiments*. Biometrika 33(4), 305–325. DOI `10.1093/biomet/33.4.305`.
- Box, G. E. P., & Wilson, K. B. (1951). *On the Experimental Attainment of Optimum Conditions*. Journal of the Royal Statistical Society Series B 13(1), 1–38. DOI `10.1111/j.2517-6161.1951.tb00067.x`.
- Morris, M. D. (1991). *Factorial Sampling Plans for Preliminary Computational Experiments*. Technometrics 33(2), 161–174. DOI `10.1080/00401706.1991.10484804`.
- Sobol, I. M. (2001). *Global sensitivity indices for nonlinear mathematical models and their Monte Carlo estimates*. Mathematics and Computers in Simulation 55, 271–280. DOI `10.1016/S0378-4754(00)00270-6`.
- Hadad, V., Hirshberg, D. A., Zhan, R., Wager, S., & Athey, S. (2021). *Confidence intervals for policy evaluation in adaptive experiments*. PNAS 118(15):e2014602118. DOI `10.1073/pnas.2014602118`.
- Johari, R., Koomen, P., Pekelis, L., & Walsh, D. (2021). *Always Valid Inference: Continuous Monitoring of A/B Tests*. Operations Research 70(3), 1806–1821. DOI `10.1287/opre.2021.2135`.
- Aronow, P. M., & Samii, C. (2017). *Estimating Average Causal Effects Under General Interference, with Application to a Social Network Experiment*. Annals of Applied Statistics 11(4), 1912–1947. DOI `10.1214/16-AOAS1005`.
- Wright, R. D., & Ramsay, T. E. Jr. (1979). *On the Effectiveness of Common Random Numbers*. Management Science 25(7), 649–656. DOI `10.1287/mnsc.25.7.649`.
- Nelson, B. L., & Matejcik, F. J. (1995). *Using Common Random Numbers for Indifference-Zone Selection and Multiple Comparisons in Simulation*. Management Science 41(12), 1935–1945. DOI `10.1287/mnsc.41.12.1935`.
- Ankenman, B. E., Nelson, B. L., & Staum, J. (2010). *Stochastic Kriging for Simulation Metamodeling*. Operations Research 58(2), 371–382. DOI `10.1287/opre.1090.0754`.
- Sargent, R. G. (2013). *Verification and validation of simulation models*. Journal of Simulation 7(1), 12–24. DOI `10.1057/jos.2012.20`.
- Ljung, L. (2010). *Perspectives on system identification*. Annual Reviews in Control 34(1), 1–12. DOI `10.1016/j.arcontrol.2009.12.001`.
