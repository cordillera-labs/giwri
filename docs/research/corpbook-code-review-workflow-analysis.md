# Corpbook code-review workflow archaeology

> **Historical, not current design.** Written in August 2026 to argue that
> GIWRI needed runtime fan-out, which has since been built. Its proposals and its
> descriptions of GIWRI are of that time; for how fan-out works now, read
> [mapped expansion runtime semantics](../mapped-expansion-runtime-semantics.md).
>
> It remains the motivating case for **nested fan-out**, which GIWRI does not
> support: a change is split into subsystems, and a large subsystem is split
> again into shards, each with its own reviewer. See "Nested expansion and shared
> templates" in [`DEFERRED.md`](../../DEFERRED.md).

## Purpose

**Superseded (2026-11-27), GIWRI mapping only:** where this analysis maps Corpbook behaviour onto GIWRI as an outcome that *routes* to a declared node or traverses a declared control edge, it uses the producer-routed (push) model GIWRI has since removed. In the current consumer-declared model the richer node declares a `when` over the producer's outcome; the producer names no successor. See [`../agent-plans/2026-11-07-consumer-declared-admission.md`](../../agent-plans/2026-11-07-consumer-declared-admission.md) and [`conditional-outcomes-and-causal-eligibility.md`](../conditional-outcomes-and-causal-eligibility.md). The archaeology itself is unchanged.

This document analyzes the real multi-agent code-review workflow in `cordillera-labs/corpbook` as a **scarred workflow specimen** for GIWRI and Empirical Agentic Graph Engineering (EAGE). It is not a code-quality review of Corpbook, and it does not treat the implementation as canonical architecture.

The code-review skill is useful precisely because it has accumulated practical requirements under pressure: input-dependent decomposition, heterogeneous deterministic and agentic routing decisions, variable fan-out, constrained context scopes, partial failures, retry, artifact repair, evidence preservation, cost controls, and side effects. It has also accumulated duplicated logic during a partially completed rearchitecture. Both facts matter.

The goal is to answer:

> What generic graph-engine semantics and evidence requirements are implied by this workflow, without making GIWRI itself understand code review, auditors, validators, claims, subsystems, or pull requests?

The strongest conclusion is that the Corpbook specimen **pressures GIWRI's current absolute “static topology, dynamic traversal” law**. The workflow needs a narrower and more useful semantic distinction:

> **Topology and expansion sites are declared; runtime data may instantiate a finite mapped set of activations with explicit item bindings, but runtime work may not invent arbitrary undeclared connectivity.**

This is best understood as **declared dynamic fan-out / dynamic multiplicity**, not unrestricted runtime graph mutation.

---

## Source scope and archaeology method

### Corpbook sources inspected

Primary runtime and author-facing sources on `cordillera-labs/corpbook` `main`:

- `.agents/skills/code-review/SKILL.md`
- `.agents/skills/code-review/run-review.py`
- `.agents/skills/code-review/setup-review.py`
- `.agents/skills/code-review/sharding.py`
- `.agents/skills/code-review/coordinate-validators.py`
- `.agents/skills/code-review/common.py` where referenced by the above
- `.agents/skills/code-review/assemble-report.py` where referenced by orchestration
- `.agents/skills/code-review/post-comments.py` where referenced by orchestration
- `.agents/skills/code-review/pipeline/run_review.py`
- `.agents/skills/code-review/pipeline/surveyor.py`
- `.agents/skills/code-review/pipeline/coordinate_auditors.py`
- `.agents/skills/code-review/pipeline/coordinate_validators.py`
- `.agents/skills/code-review/pipeline/subsystems.py`
- `.agents/skills/code-review/pipeline/file_context.py`
- `.agents/skills/code-review/harnesses/*`
- `agent-plans/completed/2026-05-10-code-review-extract-phases.md`

Representative source observations:

- `SKILL.md` tells callers to execute the root-level `run-review.py`, not `pipeline/run_review.py`.
- The root-level `run-review.py` is still a full orchestrator containing Surveyor, auditor routing, retries, artifact persistence, validation dispatch, report assembly, and usage accounting.
- `pipeline/run_review.py` says it is not run directly and that the root file is a “shim,” but the root file is not actually a thin shim in current `main`.
- The completed extraction plan records an intended migration in which Surveyor and auditor coordination were extracted from `pipeline/run_review.py`; those modules exist, but equivalent logic remains in the documented root entrypoint.

Relevant Corpbook source revisions observed during this analysis include:

- `.agents/skills/code-review/run-review.py` blob `fe3413eb42139299e9281bc0e25c74eb2b8dbf3d`
- `.agents/skills/code-review/setup-review.py` blob `ee366007194046aad1b7aa899299c0454dd2e2c1`
- `.agents/skills/code-review/sharding.py` blob `95e49f93cb6c90b4164c3ee2ccb0167f7fda9ad6`
- `.agents/skills/code-review/pipeline/surveyor.py` blob `afd510ea00242eec4231554b772080eef3f939d8`
- `agent-plans/completed/2026-05-10-code-review-extract-phases.md` blob `57d4983fe8fa4921513598cd3f3c9fd4dc280076`

### GIWRI sources inspected

Current authoritative branch: `cordillera-labs/giwri`, `agent/empirical-agentic-graph-engineering`.

- `docs/control-execution-semantics.md`
- `docs/technical-spec.md`
- `docs/research/empirical-agentic-graph-engineering.md`
- `docs/persistence-schema-freeze-requirements.md`
- `docs/research/workflow-tooling-failure-matrix.md`
- `docs/roadmap.md`

### Method

The analysis used five rules.

1. **Follow documented entrypoints before trusting module names.** A file under `pipeline/` is not assumed active merely because it looks newer.
2. **Trace produced artifacts as part of control semantics.** JSON files such as `subsystems.json` and `review-routing.json` are not incidental logs when downstream behavior or later explanation depends on them.
3. **Separate directly observed behavior from inference.** “Observed” below means the behavior is explicit in executable code or user-facing launch instructions. “Inference” means a likely architectural intention reconstructed from duplicated code or migration plans.
4. **Treat failures as evidence about missing graph semantics.** The most useful comments in the implementation are often scars from a previously silent failure mode.
5. **Translate domain policy into generic graph concepts.** “Auditor” is not a proposed GIWRI node type; it is an instance of a generic mapped stochastic action with scoped input bindings.

---

## Implementation and rearchitecture map

### High-confidence active path

**Observed.** The user-facing skill documentation launches:

```text
.agents/skills/code-review/run-review.py
```

The root orchestrator executes the following phases:

```text
Phase 0  setup-review.py
Phase 1  Surveyor
Phase 2  Auditor coordination and routing
Phase 2b Executive-summary synthesis
Phase 3  coordinate-validators.py
Phase 4  assemble-report.py
Phase 5  post-comments.py (optional)
```

The root script also owns the active `--cascade-routing`, `--split-auditors`, `--full-context-validators`, retry, limitation, review-metadata, and token-usage behavior documented by `SKILL.md`.

**Confidence: high.** This is the path explicitly instructed to callers, and the root script contains executable orchestration rather than delegation to the newer pipeline orchestrator.

### Partially migrated path

`pipeline/run_review.py` describes itself as the orchestrator module but says it is “NOT run directly” and directs use of the root “shim.” It imports extracted modules such as:

- `pipeline.surveyor`
- `pipeline.coordinate_auditors`
- `pipeline.usage`

The completed May 10 extraction plan records that this decomposition was intentionally completed for `pipeline/run_review.py` and reduced that file substantially.

**Observed contradiction:** the root `run-review.py` remains a large independent implementation of many of those same functions instead of acting as the thin compatibility shim implied by `pipeline/run_review.py`.

**Inference:** the rearchitecture successfully decomposed one implementation path but did not complete the final entrypoint cutover/deduplication.

**Confidence: high** that duplicate implementations exist; **medium** on which path maintainers intend ultimately to retain.

### Duplicated legacy/new machinery

Examples include:

| Concern | Root/older path | Extracted/newer path | Archaeology interpretation |
|---|---|---|---|
| orchestration | `run-review.py` | `pipeline/run_review.py` | duplicated active/intended entrypoints |
| Surveyor | functions in `run-review.py` | `pipeline/surveyor.py` | extracted but root copy remains |
| auditor coordination | functions in `run-review.py` | `pipeline/coordinate_auditors.py` | extracted but root copy remains |
| validation | `coordinate-validators.py` | `pipeline/coordinate_validators.py` | duplicated coordinator implementations |
| report assembly | `assemble-report.py` | `pipeline/assemble_report.py` | duplicated wrapper/module path |
| Codex harness support | root `codex*.py` | `harnesses/codex/*` | migration toward harness abstraction |
| configuration | root config files | harness-local config files | partially consolidated provider abstraction |

This is **accidental implementation complexity**, not evidence that GIWRI needs multiple orchestration representations.

### What not to infer from this mess

GIWRI should not copy:

- duplicated entrypoints;
- Python module structure;
- ad-hoc global phase dictionaries;
- filesystem naming conventions such as `functional.json` or `validation/`;
- claim-ID string formats;
- code-review-specific roles;
- the exact phase numbering.

The value is in the semantic pressure that caused the workflow to evolve.

---

## Reconstructed workflow graph

## 1. Authored/intended conceptual graph

At the domain level, the workflow is approximately:

```text
Review target
(branch / PR / current checkout)
        |
        v
Scope + immutable-ish target identity
(merge base, target ref, changed files, diff stat)
        |
        v
Semantic subsystem decomposition
(Surveyor agent)
        |
        v
Subsystem collection
        |
        +--------------------------------------------------+
        | for each subsystem                               |
        v                                                  |
Review-size + structural analysis                          |
(token estimate, directory span, hub/reference graph)     |
        |                                                  |
        +--> small/default --> merged pre-read auditor     |
        |                                                  |
        +--> medium ------> read-on-demand auditor         |
        |                                                  |
        +--> large/structural signal                       |
              |                                            |
              v                                            |
         deterministic usage graph                         |
              |                                            |
              v                                            |
         shard-planner agent                               |
              |                                            |
              v                                            |
         finite shard collection                           |
              |                                            |
              +--> map auditor(shard 1)                    |
              +--> map auditor(shard 2)                    |
              +--> ...                                     |
                                                           |
        <--------------------------------------------------+
        |
        v
Gather claims / normalize / repair / limitations
        |
        +--> optional summary synthesis
        |
        v
Claim collection
        |
        +--> map validator(claim/context)
        |       |
        |       +--> retry on execution failure
        |       +--> NEEDS_INVESTIGATION -> richer-context redispatch
        |
        v
Gather validated outcomes
        |
        v
Report assembly
        |
        +--> optional external PR-comment effect
```

This graph contains **two distinct forms of decomposition**:

1. a semantic agent partitions the whole changeset into subsystem worksets;
2. within a subsystem, deterministic structural analysis plus an optional planner can further decompose the subsystem into shards.

It also contains **two distinct fan-outs**:

- subsystem/shard -> auditors;
- claims -> validators.

The exact fan-out cardinality is input-dependent.

## 2. Actual Python control/dataflow

### Phase 0: target acquisition and scope identity

`setup-review.py` resolves a current branch, explicitly named branch, or PR head. For remote branch/PR review it resolves a target revision SHA and avoids assuming the checked-out working tree is the reviewed state. It computes:

- `branch_name`
- `base_branch`
- `merge_base`
- optional `target_ref`
- `changed_files`
- `file_count`
- `diff_stat`
- PR metadata when available
- staleness metadata
- incremental-review hints
- prior-review backup path when a previous review is rotated

This is useful graph-design pressure: **a run's semantic input is not “whatever files happen to be present.”** The reviewed source state and diff boundary are part of the execution identity.

Classification: **generic graph-engine requirement/reference case** for pinning exact input state; Git/PR mechanics themselves are **domain-specific integration policy**.

### Phase 1: semantic subsystem decomposition

The Surveyor receives the changed-file list and diff stat and returns a JSON object containing a finite list of subsystems with:

- name;
- abbreviation;
- description;
- changed files;
- context;
- optional overall `decomposition_rationale`.

The output is persisted to `.code-review/subsystems.json`, with deterministic directory names assigned for downstream consumption.

If the Surveyor fails twice, the root path falls back to deterministic top-level-directory grouping.

Important semantic point:

> `subsystems.json` is not merely a convenience file. It is a persisted routing decision that determines what downstream reviewers are told to review and therefore what they may fail to observe.

Classification:

- use of an LLM Surveyor: **domain-specific workflow policy**;
- runtime production of a finite collection used to instantiate downstream work: **generic graph-engine requirement**;
- persistence of the collection and rationale: **generic evidence requirement**.

### Phase 2: per-subsystem routing and deterministic structural decomposition

The routing layer does substantially more than “split by size.”

`sharding.py` computes:

- deterministic estimated input/token footprint;
- changed file count;
- top-level directory span;
- a changed-file reference graph based on path/reference aliases;
- connected components;
- hub-file/fan-in indicators;
- routing thresholds.

The normal modes are:

- `merged-pre-read`: one merged auditor receives pre-injected content;
- `merged-read-on-demand`: one merged auditor receives tool access to fetch needed context;
- `planner-sharded`: a planner is given a deterministic usage graph and draft state, then returns a bounded complete partition of the subsystem's changed files;
- manual `split-auditors`: three specialization agents per subsystem rather than one merged agent.

The shard planner's output is not trusted blindly. Validation requires, among other things:

- a finite non-empty shard list;
- bounded shard count;
- valid shard names;
- no unknown files;
- no duplicate assignment;
- no omitted changed files;
- stable ordering constraints.

Successful plans are annotated with estimated input size. Failed planning attempts are persisted under `planner-attempts/<subsystem>/attempt-N.json`; on eventual success the failed-attempt files are replaced with `success.json` containing the accepted plan and raw planner output.

This is a strong example of a **deterministic structural preprocessor feeding a stochastic semantic partitioner**, rather than either one being the whole routing algorithm.

### Phase 2 fan-out

For each subsystem, the orchestrator constructs a list of auditor task specifications. In planner-sharded mode it constructs one task for each runtime-produced shard. Each task is a repeated invocation of the same generic auditor machinery with differing bound data:

- subsystem identity;
- shard identity if any;
- shard file list;
- prompt/context;
- tool permissions;
- model/harness;
- output locations.

These are best modeled as **mapped activations of a declared operation**, not newly authored Summons.

The map is finite and explicit after the decomposition result is recorded.

### Phase 2 gather and failure handling

Auditor tasks execute under an asynchronous concurrency semaphore. Fan-out cardinality and physical concurrency are already distinct: the system can queue more tasks than the configured `max_concurrency` permits to run simultaneously.

The gather stage distinguishes several outcomes that were apparently learned from prior failures:

- agent execution failure;
- valid claims;
- explicit `NO_FINDINGS`;
- exit 0 with no usable artifact and no `NO_FINDINGS` marker;
- malformed/unparseable outputs recoverable by a troubleshooter;
- partial auditor failure while other auditors succeed.

A failed auditor is retried once. Crucially, an agent that exits 0 but produces no usable output is **not treated as a successful clean review**. The workflow records the corresponding files/slice as unreviewed in `review-limitations.json`.

Comments in `run-review.py` explicitly document the scar: previously one failed shard could disappear from the final interpretation because only all-auditor failure was fatal.

This maps directly onto GIWRI's distinction among:

- execution failure;
- contract failure;
- declared semantic outcome.

It strongly supports retaining that distinction.

### Phase 3: validator fan-out

Claims become another runtime-produced finite collection.

In default validator mode, the coordinator derives context by extracting referenced file paths from claim metadata, pre-reads those files/diffs, and injects the resulting content. Validators normally have only the ability to write their staged result.

If a validator reports `NEEDS_INVESTIGATION`, the workflow treats that as a semantic routing outcome and redispatches using richer/full context rather than conflating it with process failure.

Execution failures are retried once. Validation is done in waves bounded by concurrency. Repeated usage-limit failures can stop later waves and mark remaining claims as skipped/incomplete rather than pretending validation finished.

Validator outputs then pass through staged parsing, deterministic normalization/repair, schema verification, and, when needed, recovery machinery.

Again, the generic lesson is not “GIWRI needs validators.” It is:

> **A mapped activation can have a cheap/scoped execution mode whose declared outcome routes to a richer activation while preserving the first activation as evidence.**

### Phases 4 and 5

Report assembly gathers durable review artifacts into a final human-facing result.

PR comment publication is an optional external side effect. Failure to post comments is treated separately from whether the report exists; it can participate in a strict `--fail-on-incomplete` gate but is not the same fact as whether validation succeeded.

This supports GIWRI's explicit-effect model and its separation between authoritative graph result and notification/publication side effects.

---

## 3. Realized evidence/artifact graph

The workflow already approximates an evidence graph through files. Important artifacts include:

| Artifact | Meaning | GIWRI-relevant interpretation |
|---|---|---|
| setup JSON / `review-metadata.json` | exact scope/config needed for later phases | graph-instance input/config snapshot |
| `subsystems.json` | semantic decomposition plus rationale | recorded collection/routing artifact |
| `review-routing.json` | per-subsystem routing branch, thresholds, fan-out signals, planner status/plan | expansion/routing observation |
| `planner-attempts/.../*.json` | failed planner executions or accepted plan | attempt-level failure evidence and final structured result |
| subsystem auditor JSON | findings/summary from one mapped review operation | activation result artifact |
| shard-local auditor JSON | result bound to one runtime shard | mapped activation result |
| `review-limitations.json` | known coverage/context/execution limitations | explicit incompleteness evidence |
| claim provenance | harness/model/mode associated with generated findings | activation runtime provenance |
| staged validator JSON / raw output | attempted validation result | attempt/contract evidence |
| canonical validator verdict files | recorded normalized validation outcomes | validated structured outcomes |
| `validation-summary.json` | validation/routing/failure aggregate | derived run summary; should be recomputable in GIWRI where practical |
| `validator-usage.json`, `token-usage.json` | model usage, costs, phase timings | resource observations / derived aggregates |
| `review.log` | detailed operational narrative | diagnostic supplement, not sufficient authoritative provenance |
| `decision.json` | stale/scale decision required | durable pending-decision-like state, though implemented ad hoc |
| `unvalidated-trivial.json` | intentionally skipped claims | explicit traversal/filter decision |
| `final-report.md` | assembled human result | derived report artifact |
| `gh-review-payload.json` | failed/attempted external publication payload | explicit-effect evidence |
| rotated `.code-review-backup-*` | prior review preservation | coarse historical retention mechanism |

The workflow demonstrates an important law for GIWRI:

> **Routing decisions that affect visibility are part of causal provenance, not merely scheduler telemetry.**

If an auditor misses a cross-boundary implementation because its bound file/context scope excluded the needed code, later analysis must be able to distinguish that from a reasoning failure by an auditor that had the relevant evidence.

---

## Decomposition and routing semantics

## Semantic decomposition versus structural decomposition

The workflow uses a hybrid architecture rather than choosing one decomposition method.

### Semantic layer

The Surveyor operates over the whole changed-file set and diff statistics to produce named conceptual subsystems. This is stochastic/semantic and may vary across executions or model versions.

Its output is persisted with a `decomposition_rationale` when available.

### Structural layer

Within a subsystem, deterministic code computes a usage/reference graph and structural fan-out signals. For sufficiently large or structurally complex subsystems, an agent shard planner receives that deterministic graph and returns a bounded exact partition of the changed files.

Thus the actual architecture is approximately:

```text
whole changeset
    |
    v
semantic subsystem collection
    |
    +--> subsystem A
    |      |
    |      v
    |   deterministic connectivity/size analysis
    |      |
    |      +--> one activation
    |      `--> planner -> shard collection -> mapped activations
    |
    +--> subsystem B
    `--> ...
```

The important EAGE observation is that “hybrid” is currently an **engineering hypothesis**, not a demonstrated optimum. The implementation records enough ingredients to begin studying it, but no evidence found here establishes that the chosen resolution/order is best.

## Visibility as a routing output

There are several context/visibility regimes:

- merged pre-read: only injected file content is available; if the pre-read limit is exceeded, omitted files are explicitly unavailable;
- merged read-on-demand: tool access can fetch additional context;
- planner-sharded: the auditor is given a shard's changed files, while cross-subsystem information may be summarized without being the review target;
- split auditors: independent specialization agents review the same subsystem;
- optimized validators: validator context is constructed from claim-referenced files;
- full-context validators: validators receive broader tool access.

This is not merely performance tuning. It changes what evidence an activation is capable of seeing.

GIWRI therefore needs to preserve a generic distinction between:

1. **logical input item / mapped work unit**; and
2. **effective visibility/bindings/capabilities granted to the activation**.

Two activations can receive “the same task” semantically while having different evidence envelopes. Longitudinal comparison must be able to condition on that difference.

---

## Dynamic fan-out analysis

## Why this is not arbitrary dynamic topology

The Corpbook workflow does not need an agent to emit arbitrary executable graph syntax.

Instead, it repeatedly uses this shape:

```text
producer activation
    |
    v
finite collection artifact
    |
    v
declared map/expansion site
    |
    +--> same operation(item A)
    +--> same operation(item B)
    +--> same operation(item C)
    `--> ...
```

Examples:

- Surveyor subsystem list -> per-subsystem auditor routing;
- shard planner shard list -> auditor per shard;
- claim collection -> validator per claim.

The downstream operation type, connectivity, gather behavior, and permissions are known by the workflow implementation. Runtime data determines **how many activations exist and what item each receives**.

This should be modeled in GIWRI as **declared dynamic fan-out**, or more formally **runtime activation multiplicity over a declared expansion site**.

## Proposed refinement of the GIWRI law

Current GIWRI language says:

> Configuration may elaborate the graph. Execution may only traverse it.

The Corpbook specimen demonstrates a useful case that does not fit that absolute law if the collection itself is produced during execution.

Recommended refinement for architecture discussion:

> **The workflow definition declares semantic topology, expansion sites, templates, and permitted connectivity. Runtime execution may instantiate finite mapped activations from preserved collection values and may traverse declared control, but may not invent undeclared connectivity or arbitrary new action definitions.**

A shorter formulation:

> **Topology is declared; traversal and declared multiplicity may be dynamic.**

This preserves the research advantages of stable authored structure while allowing common map/fan-out semantics.

## Do mapped items become Summons?

Recommendation: **no**.

Treat the authored operation as one Summon/template. Each mapped item produces a distinct activation with:

- expansion-site identity;
- collection/result identity;
- mapped-item identity;
- item binding(s);
- effective input/content digest;
- effective permissions/bindings;
- activation identity;
- Waking identities;
- gather membership.

This avoids polluting workflow-definition lineage with thousands of ephemeral “nodes” whose only difference is data binding.

## Expansion records must be durable

A dynamic expansion should itself produce authoritative evidence sufficient to reconstruct:

```text
which expansion site?
which exact upstream collection result?
which expansion-policy revision?
how many mapped activations?
which mapped item -> which activation?
what item identity/content/binding?
what ordering/canonicalization rule?
which gather/reduce relation?
```

Corpbook's `subsystems.json`, `review-routing.json`, and shard planner artifacts are an ad hoc version of this requirement.

## Stable mapped-item identity

GIWRI should not rely solely on display ordinals such as `auditor[3]`.

For longitudinal analysis, the durable record should allow the analyst to distinguish:

- activation identity: this particular semantic execution observation;
- mapped-item identity: what work unit it represented;
- mapped-item content identity: exact data bound to it;
- partition/expansion policy identity: why this item existed;
- parent collection identity: which decomposition produced it.

In a generic system the mapped item may be a file partition, dataset shard, simulation parameter set, candidate, prompt case, render frame, or test case. GIWRI should not privilege any of those meanings.

---

## Within-run and longitudinal statistical comparability

Dynamic fan-out does **not** destroy statistical comparability by itself.

A mapped activation already receives data that differs from other activations; runtime production of the item is simply another observed dimension of that data-generating process.

The hierarchy exposed by this specimen is naturally:

```text
workflow definition revision
  -> graph instance
    -> expansion site
      -> expansion/collection result
        -> mapped item / partition
          -> activation
            -> Waking / retry
              -> structured outcome/evidence
```

This supports multiple valid units of analysis.

### Within one graph instance

Analysts can compare mapped activations across partitions while conditioning on:

- partition size;
- estimated context/token load;
- structural connectivity;
- hub-file presence;
- visibility mode;
- model/harness;
- retry ordinal;
- routing branch;
- shard/planner provenance.

### Across graph instances

Analysts can compare:

- the same expansion policy across different workloads;
- equivalent mapped-item cohorts across workflow revisions;
- semantic versus structural decomposition treatments;
- context-scope policies;
- replication/fan-out policies;
- different model/runtime cohorts.

### Avoid “one run = one sample” as a hard assumption

GIWRI's evidence model should preserve hierarchy rather than decide one statistical unit in the kernel. Some analyses will be activation-level; others graph-instance-level; still others workload- or definition-revision-level.

The kernel should record facts. EAGE analysis should choose the statistical model.

### Critical confound: selection/routing policy

Mapped activations are not automatically IID samples.

For example, the planner may route larger or more connected subsystems into more shards or richer context modes. A naive comparison of auditor success across modes could mistake **selection effects** for causal effects.

Therefore the evidence must preserve:

- routing decision inputs;
- thresholds/configuration;
- selected branch;
- expansion policy;
- workload descriptors available at selection time.

Corpbook already records much of this in `review-routing.json`. GIWRI should generalize the pattern.

---

## Failure-mode and recovery observations

The specimen exposes several failure modes that should be explicit GIWRI reference cases.

### 1. Successful process exit with unusable output

**Observed scar.** Auditor exit code 0 with no claims and no explicit `NO_FINDINGS` marker was previously capable of being interpreted as silence/cleanliness. Current code explicitly records it as an unreviewed slice.

GIWRI implication: **RETAIN** execution failure / contract failure / semantic outcome separation.

Reference case: process exits 0 but fails required structured-result contract; downstream “no findings” branch must not run.

### 2. Partial fan-out failure hidden by aggregate success

**Observed scar.** One shard can fail while others succeed. Current code records an explicit limitation and only throws the all-auditor fatal error if every auditor fails twice.

GIWRI implication: each mapped activation must have independent durable resolution state; graph-instance terminal policy must not erase unresolved/failed slices.

Reference case: 17-way map where one item fails twice and 16 complete; gather must expose partial/incomplete semantics explicitly.

### 3. Routing/context truncation can masquerade as model failure

**Observed.** Pre-read has a hard total-line budget; omitted files are explicitly declared inaccessible. Default mode can record a limitation recommending rerun with broader routing.

GIWRI implication: effective input bindings/visibility are causal provenance.

Reference case: same operation and mapped item under narrow versus broad read bindings, with a downstream outcome dependent on omitted context.

### 4. Planner output may be syntactically valid but semantically invalid

**Observed.** Shard plans are validated for omissions, duplicates, unknown files, bounded cardinality, and ordering. Failed attempts can be retained and fed back to one retry.

GIWRI implication: strong support for contract-failure semantics and prior-failure evidence without substitution.

Reference case: stochastic node produces invalid collection partition; retry receives validation errors and prior attempted output as evidence.

### 5. Retry is local to one task, not new workflow recurrence

**Observed.** Surveyor, auditor, planner, and validator paths each use bounded attempt retries for failures/nonconformance; these are not conceptual revisits of the whole code-review phase.

GIWRI implication: **RETAIN** retry versus revenance distinction.

### 6. Richer-context fallback is not retry

**Observed.** Validator `NEEDS_INVESTIGATION` routes to fuller investigation. This is semantically different from retrying a crashed validator with unchanged conditions.

GIWRI implication: generic structured outcome -> declared control edge should remain distinct from attempt retry.

Reference case: cheap scoped node returns `insufficient_evidence`, causing a richer-capability descendant activation.

### 7. Recovery/normalization can itself become hidden work

**Observed.** Auditor/validator artifacts may be normalized, repaired, quarantined, or recovered by additional logic/agents.

GIWRI implication: when such work matters experimentally, it should be represented as explicit activations/evidence rather than invisible parser magic. Cheap deterministic canonicalization may remain publication/contract machinery if its semantics are tightly bounded.

Architecture question: where is the line between engine contract normalization and workflow-visible recovery?

### 8. External publication is a separate effect

**Observed.** Report generation and PR-comment publication are separate. Publication can fail while review evidence remains.

GIWRI implication: **RETAIN** explicit shared/external effects and avoid making notification/publication delivery authoritative execution truth.

### 9. Resume granularity is currently coarse

**Observed.** Root `run-review.py` has `--resume-validation-only`, persisting `review-metadata.json` so validation/report assembly can be rerun without rerunning setup/auditors.

It is **not** a general task-level wake-list reconstruction system. Auditor interruption/resume appears to depend primarily on filesystem artifacts and phase-specific recovery rather than a durable generic activation scheduler.

GIWRI implication: the Corpbook workaround supports, rather than weakens, GIWRI's planned stronger model of activation-level recorded history and wake-list reconstruction.

### 10. Historical retention is coarse but clearly valuable

**Observed.** Prior `.code-review` directories are rotated/backed up; planner failures and malformed artifacts are deliberately retained in several paths because diagnosis depends on them.

GIWRI implication: **RETAIN** successful publication, failed-attempt evidence, scratch, and historical retention as distinct commitments.

---

## Classification of observed behaviors

| Observed behavior | Classification | GIWRI lesson |
|---|---|---|
| root/pipeline duplicated orchestrators | accidental implementation complexity | do not copy; one authoritative execution semantic model |
| duplicate harness/config paths | accidental implementation complexity | stable generic action/runtime contract matters more than module layout |
| Git branch/PR merge-base logic | domain-specific integration policy | generic engine only needs exact pinned project/input state |
| Surveyor semantic subsystem grouping | domain-specific policy implemented using generic primitive | stochastic collection-producing action |
| deterministic file reference graph | useful implementation mechanism | deterministic preprocessing/action can feed same map primitive |
| hybrid semantic + structural partitioning | domain-specific current hypothesis | GIWRI must allow composition and preserve enough evidence to compare alternatives |
| runtime shard list | generic graph-engine requirement | declared dynamic fan-out over preserved finite collection |
| split auditors | domain-specific replication policy | generic N-fold mapped/replicated execution policy |
| pre-read versus read-on-demand | useful implementation mechanism and domain policy | generic differences in bindings/capabilities must be provenance |
| full-context validator fallback | domain policy using generic branch | structured outcome can route to richer declared node |
| `NO_FINDINGS` vs no output | generic graph-engine requirement | semantic negative outcome distinct from contract failure |
| auditor retry | generic graph-engine requirement | retry = another Waking for same activation |
| planner retry with rejected draft as context | generic graph-engine reference case | prior evidence availability independent of substitution |
| `review-routing.json` | useful implementation mechanism | expansion/routing decisions should be authoritative typed evidence |
| `subsystems.json` | useful implementation mechanism | runtime collection artifact should be durable and addressable |
| `review-limitations.json` | useful implementation mechanism | incomplete coverage must remain first-class evidence |
| claim IDs/severity vocabulary | domain-specific policy | do not encode in GIWRI ontology |
| staged/canonical verdict filenames | implementation/domain detail | GIWRI needs contracts, not filename conventions |
| concurrency semaphore | generic resource mechanism | cardinality != concurrency |
| PR comments | domain-specific external effect | generic `effect` contract |
| backup rotation | coarse useful mechanism | GIWRI history should supersede ad hoc directory rotation |

---

## Mapping Corpbook mechanisms to GIWRI generic primitives

| Corpbook mechanism | Proposed generic GIWRI representation |
|---|---|
| reviewed branch/PR + merge base + target SHA | immutable project/input state + graph-instance configuration |
| Surveyor | ordinary stochastic Summon producing structured collection artifact |
| `subsystems.json` | recorded collection result with item identities and provenance |
| file-connectivity analysis | deterministic Summon/action eligible for exact reuse when contract permits |
| size/hub routing thresholds | declared deterministic routing policy/configuration |
| shard planner | stochastic collection-transforming Summon with structured output contract |
| planner validation | result contract; invalid output = contract failure |
| planner retry guidance | retry Waking with selected prior failure evidence |
| shard list | finite mapped collection |
| auditor per shard/subsystem | mapped activation of one declared Summon/template |
| split auditors | replication/multiplicity policy over mapped item |
| `max_concurrency` | scheduler/resource ceiling independent of activation cardinality |
| pre-injected file content | explicit immutable `read` bindings/materialized evidence |
| read-on-demand tools | broader declared read/capability envelope |
| inability to read omitted files | effective binding/visibility fact in activation provenance |
| auditor output | structured result + output artifacts |
| `NO_FINDINGS` | valid declared negative/empty semantic outcome |
| no artifact after exit 0 | contract failure |
| retry after process failure | same activation, another Waking |
| `NEEDS_INVESTIGATION` | valid structured outcome traversing declared control edge |
| richer validator redispatch | new downstream activation, not retry |
| review limitation | explicit incomplete/coverage evidence |
| claim collection | runtime finite collection for next map site |
| validator per claim | second dynamic map site |
| report assembly | deterministic/ordinary gather/reduce action |
| PR commenting | explicit external effect |
| phase/token summaries | downstream analytics derived from typed execution evidence |

---

## Architecture-pressure findings

## REFINE — “static topology, dynamic traversal”

This is the strongest finding.

Current GIWRI docs prohibit produced data from creating nodes/edges during execution and require configuration-time elaboration of repeated structure. That cannot naturally express a runtime collection produced by an upstream stochastic partitioner unless GIWRI either:

1. preallocates an arbitrary maximum number of phantom nodes;
2. treats the map as one opaque mega-node, losing per-item execution identity; or
3. introduces a controlled dynamic-expansion primitive.

Corpbook strongly favors option 3.

Recommended semantic boundary:

> Declared topology includes a map/expansion site and its downstream action template. A preserved finite collection may instantiate mapped activations and their item bindings at runtime. Runtime expansion cannot introduce undeclared node kinds, undeclared connectivity, or unconstrained executable graph definitions.

This is a **REFINE**, not a rejection, of the inspectability goal.

The authored experimental object remains stable at the template/expansion-site level; the realized activation graph records cardinality and bindings.

## RETAIN — boring kernel, rich immutable evidence

Corpbook's own survival mechanisms repeatedly move important decisions into files because later explanation requires them: subsystem decomposition, routing choice, planner attempts, validation state, limitations, token usage.

GIWRI's law is correct. The improvement is to make such evidence typed and causally linked rather than conventionally named files plus logs.

## RETAIN — execution/contract/semantic outcome distinction

The Corpbook “exit 0 but no artifact” scar is a direct real-world confirmation of this design choice.

## RETAIN — retry versus revenance

Corpbook contains many local retries that should not consume any conceptual loop/revisit budget. GIWRI's current distinction is useful and should remain.

## RETAIN — fan-out cardinality versus concurrency

Corpbook already independently controls task cardinality and `max_concurrency`. This supports the existing GIWRI distinction.

## REFINE — activation identity must include expansion provenance

The persistence freeze currently asks how activation/Waking identities become merge-safe. Dynamic maps add another record-shape requirement:

For a mapped activation, durable provenance must identify the **expansion instance and mapped-item binding** that caused that activation to exist.

This does not necessarily mean mapped item identity is part of the activation ID encoding, but the relationship must be durable, merge-safe, and queryable.

Suggested conceptual records:

```text
ExpansionSiteId          stable definition entity
ExpansionInstanceId      one runtime expansion observation
CollectionResultId       recorded upstream collection
MappedItemId             item identity within/derived from collection
ActivationId             semantic execution observation
WakingId                 physical attempt
```

Exact encoding remains open.

## REFINE — pin “elaborated graph” terminology

Current GIWRI language assumes a canonical elaborated graph exists at graph-instance creation. With runtime maps, distinguish:

- **authored/template graph**: definition revision;
- **pre-execution elaborated graph**: configuration-derived static expansion known before execution;
- **runtime expansion records**: finite mapped activation sets produced by declared expansion sites;
- **realized activation/provenance graph**: historical DAG of what actually occurred.

Do not force runtime mapped items into definition-history revisions.

## REOPEN — how collection values participate in causality/reuse

A collection-producing activation may be deterministic or stochastic.

Examples from Corpbook:

- deterministic changed-file connectivity analysis;
- stochastic semantic subsystem decomposition;
- stochastic shard planner constrained by deterministic graph data.

GIWRI needs a clear generic rule for exact reuse of a recorded collection result and for whether reusing the collection also reuses the exact mapped-item set. The answer should follow ordinary action reuse contracts, not special “dynamic graph” semantics.

A reused deterministic collection should be able to recreate the same expansion without rerunning its producer. A stochastic collection with `reuse=never` should produce a new expansion observation even if its declared inputs match.

## REOPEN — partition/visibility identity in comparability fingerprints

If two mapped activations have the same command/model but different allowed read bindings, they are not operationally equivalent.

The current comparability/fingerprint design should explicitly reserve room for:

- effective mapped input/content identity;
- effective immutable read bindings;
- capability envelope relevant to observable behavior;
- expansion/routing policy revision.

Otherwise longitudinal analysis may pool observations that were not given comparable evidence.

## REFINE — incomplete coverage as graph state/evidence

Corpbook distinguishes “no findings” from “this shard was never successfully reviewed.” GIWRI should ensure gather/reduce logic can reason over unresolved/failed mapped items without requiring domain-specific interpretation.

A gather should be able to receive both recorded successful child outcomes and explicit incomplete/failure metadata under declared policy.

## RETAIN — partial resume via recorded activation history

Corpbook's phase-specific `--resume-validation-only` is useful but coarse. It illustrates why GIWRI should implement the stronger generic wake-list reconstruction model instead of a collection of subsystem-specific `--resume-X` modes.

## DEFER — code-review-specific routing algorithms

Do not put connectivity graphs, diff stats, token heuristics, subsystem planners, claim validators, or severity policy in GIWRI. They should become a reference Ritual built *using* generic primitives.

## DEFER — statistical interpretation

Do not make the kernel decide whether two mapped activations are valid exchangeable samples. Preserve hierarchy and covariates; let EAGE analytics decide.

---

## Proposed additions to the GIWRI failure-mode matrix

### Runtime-produced finite fan-out cannot be represented without either opacity or controlled expansion

**Reference problem:** an upstream action returns 7 work items; a declared downstream operation must run once per item.

**Mechanisms to compare:** dynamic task mapping, map/fan-out collections, plan-time expansion, child workflows, runtime DAG mutation.

**GIWRI decision target:** declared expansion sites with runtime activation multiplicity; no arbitrary runtime connectivity creation.

### Dynamic expansion decision is lost, making later results uninterpretable

**Reference problem:** downstream failure may be due to poor partitioning rather than poor execution.

**Mechanisms:** persisted map inputs, scheduler event history, generated DAG snapshots, explicit collection artifacts.

**GIWRI decision target:** durable expansion record linking upstream collection, mapped item, activation, and expansion policy.

### Scoped input routing hides necessary cross-boundary evidence

**Reference problem:** a mapped worker receives only one partition and misses a dependency outside its read scope.

**Mechanisms:** full shared workspace, explicit read bindings, dependency closure, read-on-demand, overlapping partitions, capability escalation.

**GIWRI decision target:** effective read/binding scope is explicit provenance; narrow scope must not be confused with complete visibility.

### Partial mapped failure is mistaken for an empty/negative aggregate

**Reference problem:** 16 workers report no issue and one worker never produces a valid result; gather emits “clean.”

**Mechanisms:** fail-fast, best-effort map, partial result objects, explicit unresolved state.

**GIWRI decision target:** contract failure/unresolved mapped item remains observable to gather and final graph policy.

### Selection policy confounds longitudinal comparison

**Reference problem:** large/high-connectivity items are preferentially routed to richer modes, then richer mode appears to have worse outcomes.

**Mechanisms:** routing logs, treatment metadata, workload covariates, propensity/selection modeling at analysis layer.

**GIWRI decision target:** preserve decision inputs and selected routing policy; do not infer causality in kernel.

### Runtime map item identity drifts across changed partition boundaries

**Reference problem:** `worker[3]` in one run is unrelated to `worker[3]` in another.

**Mechanisms:** ordinal identity, content identity, key-based map identity, explicit item IDs.

**GIWRI decision target:** ordinals are display/order metadata, not longitudinal identity; preserve item content/key/provenance separately.

### Deterministic and stochastic collection producers require different reuse semantics

**Reference problem:** deterministic partition should be reusable; stochastic semantic partition should intentionally resample.

**Mechanisms:** cache keys, memoization, forced execution, seed identity.

**GIWRI decision target:** ordinary action reuse policy governs collection producers; expansion consumes the recorded result without inventing special purity assumptions.

---

## Proposed reference Ritual additions

### Adaptive finite map

```text
input -> partition -> map(worker) -> gather
```

Partition count depends on runtime data. Verify exact expansion provenance, finite cardinality, item bindings, concurrency independence, and partial resume.

### Hybrid decomposition

```text
input
  -> semantic coarse partition
  -> deterministic structural analysis per partition
  -> optional secondary planner
  -> map(worker)
```

Verify composition of deterministic and stochastic collection producers without special node semantics.

### Scoped-visibility miss

Two mapped items are reviewed under explicit narrow read scopes; the test fixture places a required dependency outside one scope. Verify that provenance makes the missing visibility queryable and that the workflow can route to a broader-context fallback.

### Partial mapped contract failure

One mapped process exits 0 without its required structured output. Verify it is a contract failure, not a valid empty result, and gather cannot silently describe the entire map as clean/successful.

### Map expansion + interruption + resume

A 20-item collection expands; 11 activations are recorded; execution stops. Resume should reconstruct the remaining 9 without rerunning the 11 or requiring a live scheduler continuation.

### Stochastic partition rerun

Same exact input, semantic partitioner configured `reuse=never`, two graph instances. Verify distinct collection/expansion observations and longitudinally comparable but non-identical partition sets.

### Deterministic partition exact reuse

Same exact input, deterministic partitioner with exact reuse. Verify producer substitution can recreate/resolve the same collection and mapped expansion semantics without physical execution of the producer.

### Richer-context control branch

Mapped action receives narrow context and returns structured `insufficient_evidence`; a declared branch activates a broader-context operation. Verify this is not counted as retry.

---

## Implications for EAGE experiments

The Corpbook workflow is already an unusually rich future EAGE specimen because it exposes several independent experimental variables:

- semantic subsystem decomposition policy;
- deterministic structural decomposition policy;
- order/resolution at which those are composed;
- map cardinality/shard count;
- merged versus split replication;
- pre-read versus read-on-demand visibility;
- scoped versus full-context validation;
- model tier;
- concurrency;
- retry policy;
- broader-context fallback policy.

The most important warning is that these variables are currently intertwined by routing heuristics. Historical data alone will not establish causal superiority without matched cohorts or deliberate interventions.

A particularly substantial follow-up research question is:

> **How should agentic software-engineering work be decomposed into context-bounded parallel tasks?**

This is larger than a GIWRI design question. Plausible treatments include:

- semantic-only decomposition;
- structural/connectivity-only decomposition;
- semantic coarse -> structural fine decomposition;
- structural coarse -> semantic regrouping;
- overlapping partitions;
- narrow read scopes;
- whole-repository read scopes;
- variable replication per partition.

The current Corpbook hybrid should be treated as a surviving practical hypothesis, not as an established optimum.

GIWRI's responsibility is to make those treatments expressible and measurable without encoding a preferred answer.

---

## Architecture-freeze decision summary

| Area | Decision pressure | Recommendation |
|---|---|---|
| static topology law | real workflow requires runtime item cardinality | **REFINE** to declared dynamic expansion |
| arbitrary runtime graph mutation | not required by specimen | **RETAIN rejection** |
| Summon/activation distinction | maps fit naturally as many activations of one template | **RETAIN and extend provenance** |
| activation identity | needs expansion/item causality | **REFINE before schema freeze** |
| elaborated graph identity | pre-run graph no longer tells whole runtime expansion story | **REFINE terminology/model** |
| execution/contract/semantic outcomes | strongly validated by real scars | **RETAIN** |
| retry/revenance | strongly validated | **RETAIN** |
| reuse/evidence separation | planner retry and deterministic/stochastic partition cases support it | **RETAIN** |
| read/edit/create/scratch/effect | visibility/effects specimen fits well | **RETAIN** |
| effective binding provenance | necessary to explain routing misses | **REFINE / ensure durable fields** |
| cardinality vs concurrency | demonstrated directly | **RETAIN** |
| partial resume | Corpbook workaround is weaker than proposed GIWRI model | **RETAIN GIWRI stronger design** |
| incomplete/limitation evidence | essential to avoid false clean results | **REFINE as generic typed evidence** |
| analytics hierarchy | mapped activations remain comparable with covariates | **DEFER interpretation, preserve hierarchy** |
| code-review concepts | should remain workflow-level | **DEFER / reject from kernel ontology** |

---

# What GIWRI must learn from this workflow without becoming a code-review engine

The Corpbook review workflow should become a reference specimen because it already exhibits the kind of behavior GIWRI is meant to make explicit: deterministic and stochastic nodes coexist, an upstream result determines a finite amount of parallel work, different activations receive different scoped evidence, some failures are worth retaining, retries are distinct from semantic fallback, and later interpretation depends on knowing exactly why work was routed the way it was.

The generic lessons are:

1. **A collection-producing action is ordinary computation.** Whether the collection came from an LLM, connectivity algorithm, database query, test discovery process, or simulation parameter generator should not matter to GIWRI.
2. **A declared map over that collection is ordinary graph structure.** Runtime cardinality does not require arbitrary runtime graph authoring.
3. **The expansion decision is evidence.** The engine must retain enough information to reconstruct why each mapped activation existed and what it could see.
4. **Visibility is part of the effective input contract.** If routing restricts read scope, that fact belongs in provenance and comparability analysis.
5. **Mapped activations are legitimate observations.** They can be compared within one graph instance and across runs as long as the evidence hierarchy and relevant covariates are preserved.
6. **A missing result is not a negative result.** Corpbook learned this through a real silent-failure mode; GIWRI should encode the distinction structurally.
7. **Partial fan-out success must not erase incomplete regions.** A gather needs explicit policy over recorded, failed, unresolved, reused, and skipped children.
8. **Retries are attempts; richer semantic fallbacks are graph traversal.** Do not collapse them.
9. **Ad hoc artifact directories are a prototype of a provenance store, not a model to copy.** GIWRI can make the same evidence queryable, immutable, identity-preserving, and longitudinal.
10. **The routing algorithm belongs outside the engine.** GIWRI should make Corpbook's semantic partitioner, connectivity analysis, planner, auditors, and validators expressible as ordinary nodes. It should never acquire special concepts called “auditor,” “claim,” “subsystem,” or “validator.”

The most consequential architecture change suggested by this specimen is therefore narrow:

> **Keep declared semantic topology, but allow declared finite map/fan-out sites to instantiate runtime activations from preserved collection values. Preserve the expansion, item bindings, effective visibility, and activation outcomes as immutable evidence.**

That appears sufficient to capture the real workflow without opening the door to opaque self-modifying runtime graphs, and it strengthens rather than weakens EAGE: the authored map site remains a stable experimental object, while realized cardinality becomes another measurable property of execution.
