# Reconstruction fidelity metric

**Status:** research metric definition, predeclared ahead of implementation and first experiments; not execution semantics
**Scope:** how the fidelity of an ablative reimplementation attempt is defined, measured, scored across parallel replicates, and reported; interaction with the coverage gate, mutation witness evidence, and GIWRI's mapped fan-out and evidence semantics

Ablative Reimplementation removes or withholds a bounded portion of a working implementation and reconstructs required behavior from surviving evidence. For that practice to be a research program rather than a demonstration, **reconstruction fidelity must be a predeclared, recomputable, replicate-comparable measurement** — defined before the first substantial experiment runs, so results cannot quietly select the metric that flatters them.

This document defines that metric. It is a companion to [`empirical-agentic-graph-engineering.md`](research/empirical-agentic-graph-engineering.md) and is subject to the pre-registration, recomputability, and evidence-retention requirements in [`eage-paper-and-preliminary-results-plan.md`](research/eage-paper-and-preliminary-results-plan.md).

---

## 1. Fidelity is measured against the contract, not the corpse

The single most important framing decision:

> **Fidelity means preservation of required behavior, not similarity to the ablated implementation.**

A reconstruction that diverges from the baseline where the baseline was buggy is *better*, not worse. Any metric that rewards resemblance to the removed code — source diffing, AST distance, exact output matching against the baseline as oracle — measures the wrong thing and actively punishes the outcome Necro Engineering seeks: reconstruction with less complexity, less legacy cruft, and fewer inherited defects.

Required behavior is defined by the **surviving evidence net**: the visible test subset, declared contracts and interfaces, engineering rules, and any explicit specification retained across the ablation boundary — plus behavior later confirmed as required through divergence adjudication (§4).

The baseline implementation is used only as a *differential comparator* to surface candidate divergences. It is never itself the oracle of correctness.

---

## 2. The metric is a vector with one pre-registered primary endpoint

No single scalar honestly captures "the rewrite worked." Fidelity is reported as a small vector of components (§3–§6), with one predeclared primary endpoint (§7) for hypothesis testing. Collapsing the vector into an aggregate score post hoc, or promoting a secondary component to primary after results exist, invalidates the comparison.

The components:

1. **Held-out witnessed pass rate** — generalization beyond the visible evidence net.
2. **Differential divergence rate, with adjudication** — unwritten invariant mass.
3. **Mutation-witness parity** — whether the surviving suite still grips the new implementation.
4. **Complexity delta** — co-primary, because behavior preservation at *equal or greater* complexity fails the program's thesis.

Cost (tokens, wall clock, retries) is recorded as a secondary observable for every attempt but is not a fidelity component.

---

## 3. Held-out witnessed pass rate

Before ablation, the baseline test suite for the ablated region is partitioned:

- a **visible subset**, retained in the surviving evidence net and available to the reconstruction attempt;
- a **witness subset**, withheld from the reconstruction attempt and applied only at scoring time.

The reconstruction attempt may iterate against the visible subset freely. Visible-subset pass rate is therefore expected to sit near ceiling and **carries almost no information**; it is recorded but never reported as fidelity.

> **The held-out witnessed pass rate — the fraction of the withheld witness subset the reconstruction passes on first scoring — is an unbiased estimator of generalization beyond the stated invariants.**

Design requirements:

- The partition is drawn *before* ablation and recorded as immutable evidence; the reconstruction branch must be structurally unable to observe the witness subset.
- The partition is **re-randomized per replicate** (or per replicate block) so no single split biases a cohort.
- Partition stratification (by module, by mutation-witness strength, by test age) is permitted but must be predeclared.
- A witness test that fails against the *baseline* at partition time is quarantined from scoring; it witnesses nothing.

### Interaction with the 100% coverage gate

The project's standing 100% coverage requirement (see [`CONTRIBUTING.md`](../CONTRIBUTING.md) and [`engineering-rules.md`](engineering-rules.md)) must be interpreted against the **visible subset only** during reconstruction. The reconstruction branch cannot cover tests it cannot see. Coverage against the full suite is evaluated at scoring time as an observable, not as a gate on the attempt. Without this rule, the coverage gate and the held-out design contradict each other.

---

## 4. Differential divergence rate and adjudication

Property-based and fuzz-generated inputs are executed against baseline and reconstruction side by side, over the preserved public interface of the ablated region.

- The raw metric is **divergences per N generated inputs**: cheap, automatic, comparable across replicates.
- Raw divergence is *not* raw infidelity. Each divergence is a candidate; a sampled subset is **adjudicated** into:
  - `baseline-correct` — the reconstruction lost required behavior (true infidelity);
  - `reconstruction-correct` — the baseline was wrong; the divergence is an improvement;
  - `both-wrong` — neither satisfies the contract;
  - `contract-underspecified` — the evidence net does not decide the case.

> **The `contract-underspecified` bucket is a first-class research output, not noise.** Each entry is an invariant the evidence net failed to state. Feeding adjudicated cases back into the suite as new witnessed invariants is the concrete mechanism of the self-reinforcing loop — with a recorded provenance trail from divergence to new invariant.

Adjudication is expensive (human or high-effort agent review), so it is sampled; the sampling rate and procedure are predeclared. The **adjudicated divergence rate** is the raw rate scaled by the sampled fraction of `baseline-correct` + `both-wrong` outcomes, with the raw unadjudicated rate reported alongside it as the degraded fallback when adjudication budget is exhausted.

Input generation must be derived from the *interface and contract*, not from the surviving test suite, or it inherits the suite's blind spots.

---

## 5. Mutation-witness parity

The held-out and differential measurements can both be satisfied by a reconstruction structured so that the tests no longer grip it — behavior preserved, but future faults undetectable. Mutation witness evidence (see the Mutation Witness Analysis practice in [`README.md`](../README.md)) closes this gap:

> **Run the mutation battery against the reconstruction: the surviving suite should detect introduced faults in the new implementation at a rate comparable to its detection rate against the baseline.**

Parity is reported as the ratio of post-reconstruction mutation detection rate to the baseline's recorded detection rate for the same region. A reconstruction that passes everything while collapsing this ratio has evaded the evidence net, not satisfied it, and the longitudinal witness ledger must record that generation as degraded.

---

## 6. Complexity delta as co-primary

The program's thesis is not "reconstruction preserves behavior." It is **"reconstruction preserves behavior at lower complexity."** A metric that ignores complexity lets a bloated faithful clone score perfectly.

Complexity is measured relative to the ablated baseline region using predeclared measures (candidates: source size, dependency count/fan-in, rule-violation pressure, agreed structural complexity measures — the specific basket must be pinned before first use and held stable across generations). Per replicate, fidelity and complexity are reported **as a frontier**, not folded into one number: the interesting result is the shape of the trade-off across the replicate population, and whether reconstructions dominate the baseline (equal fidelity, lower complexity) rather than merely trading along the curve.

---

## 7. Primary endpoint

> **The pre-registered primary endpoint is the adjudicated divergence rate on held-out and generated inputs.**

Rationale:

- it is the hardest component to game: the reconstruction attempt never sees the witness subset or the generated inputs, and adjudication removes credit-taking on baseline bugs;
- it directly tests the program's central disagreement with rewrite folklore — that the *unwritten* invariant mass in agent-generated code under a maintained evidence net is small;
- it degrades gracefully to the raw divergence rate when adjudication budget runs out, with the degradation explicitly reported.

All other components are co-reported. Substantial experiments predeclare the primary endpoint, replicate count, partition procedure, adjudication sampling, and analysis plan per the requirements in [`eage-paper-and-preliminary-results-plan.md`](research/eage-paper-and-preliminary-results-plan.md).

---

## 8. Parallel replicates and what the distribution means

A single reconstruction attempt is an anecdote. The experimental unit is a **cohort**:

- **K parallel reconstruction attempts** are launched from the *identical* interred state and identical surviving evidence net, differing only in sampling (and, in swap conditions, the reconstructing agent).
- Each replicate is scored independently with the full vector.
- The cohort is reported as a **distribution**: median, dispersion, and worst case — never the mean alone, and never the best case as the headline.

The distribution is itself a research object:

> **Dispersion measures how deterministic reconstruction is given a fixed evidence net. A net that produces tight fidelity distributions constrains reconstruction; a net that produces wide ones merely filters it.**

Two predeclared longitudinal predictions this metric exists to test:

1. **The ratchet prediction.** If the self-reinforcing-discipline hypothesis is right, median fidelity should improve and dispersion should shrink across generations as adjudicated divergences and mutation-witness evidence accumulate into the net.
2. **The overfit discriminator.** The improvement must persist when the reconstructing agent is swapped for a different model (a clean two-sample comparison between cohorts). If fidelity holds only for the agent the suite co-evolved with, the net is overfit to one model's failure modes and the "discipline" claim fails.

Both predictions are falsifiable with this metric and should be written into the pre-registration of the first multi-generation study.

---

## 9. GIWRI-native realization

The cohort design maps directly onto frozen GIWRI semantics and should be realized as a Ritual rather than offline scripting:

- **K replicates are a declared mapped expansion** over a preserved finite collection of attempt seeds, gathered for cohort scoring — exercising exactly the fan-out and gather semantics recently frozen (see [`control-execution-semantics.md`](control-execution-semantics.md)).
- **Scoring runs as ordinary workflow nodes.** Witness-subset execution, differential drivers, mutation batteries, and complexity measurement are evaluator-shaped participants with declared inputs and effects — GIWRI remains semantically opaque to their purpose, per the design laws.
- **Every reported number must be recomputable from immutable retained evidence**: the partition record, per-replicate scoring outputs, adjudication records, and mutation results are provenance-tracked artifacts, satisfying the recomputability requirement in [`eage-paper-and-preliminary-results-plan.md`](research/eage-paper-and-preliminary-results-plan.md).
- **The witness subset's invisibility is enforced structurally**, not by convention: the reconstruction branch's declared inputs simply do not include the witness partition. Immutable state is shared, mutable state is private; evidence the attempt must not see is evidence it is never handed.
- The healthy baseline is a preserved project state; reconstruction attempts live in bounded descendant states per [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md), and failed cohorts are ordinary history — Interment retires lineages, it does not erase the fossil record.

---

## 10. What this metric does not claim

- Passing the witness subset and showing a low adjudicated divergence rate does **not** prove the reconstruction is equivalent to, safer than, or better than the baseline. It bounds infidelity with respect to the evidence net and the generated input distribution — nothing more.
- The metric does not measure output *quality* beyond the contract (performance, readability, idiom). Those are separate observables if a study needs them, and must be predeclared separately.
- The metric is defined for bounded ablations with a preserved baseline and a coherent public interface. Architectural Repartitioning experiments, where the interface itself is challenged, will require an extension of §4's differential design; that extension is out of scope here and must be defined before such experiments are scored.
