# Workflow tooling failure-mode matrix — architecture-freeze research

**Status:** Architecture-freeze research artifact  
**Scope:** Primary-source mechanism comparison for GIWRI architecture-critical semantics  
**Canonical plan:** [`workflow-tooling-failure-matrix.md`](workflow-tooling-failure-matrix.md)

## Executive conclusion

The comparison supports GIWRI's current high-level direction, but it also exposes several places where the architecture should be made more explicit before durable schema freeze.

The most important finding is that mature workflow systems buy reliability by placing strong restrictions somewhere:

- build systems restrict the action's visible inputs and reuse identity;
- Nix pushes harder toward immutable, precisely specified derivations;
- Temporal restricts durable control code to deterministic replay and pushes nondeterministic/side-effecting work into Activities;
- scientific workflows make task identity and successful work directories/cache metadata central to resume;
- Airflow and Argo persist scheduler/task state and provide retries, suspension, dynamic mapping, and memoization, but leave substantial correctness responsibility around idempotent effects and cache keys to workflow authors;
- LangGraph persists mutable graph state and can replay/restart node code around interrupts, which requires users to make pre-interrupt side effects idempotent.

GIWRI's proposed trade is therefore defensible and distinctive:

> **Do not require arbitrary agentic work to become pure or replay-deterministic. Instead, make semantic activation boundaries, attempts, recorded outputs, effects, reuse claims, and execution evidence explicit and durable.**

That trade does *not* eliminate hard problems. It moves them. In particular, GIWRI must be unusually precise about transactional publication, external-effect uncertainty, retry safety, stable attempt identity, exact versus evidentiary reuse, and the difference between “process exited” and “semantic activation recorded.”

The architecture should **retain** its current separation of static authored topology from realized traversal, retries from revenance, exact substitution from evidence availability, immutable state from explicit shared effects, and raw evidence from derived interpretation. The principal architecture changes recommended here are:

1. add an explicit **effect-attempt / effect-record evidence model** capable of representing unknown or ambiguous external-effect completion;
2. make **idempotency / deduplication strategy** part of declared effect/retry contracts rather than a prose recommendation;
3. explicitly represent **record phases** so crash recovery can distinguish process completion, output validation, durable artifact publication, provenance record, and unresolved external effects;
4. keep static-topology/dynamic-traversal as the default research law, but preserve a future **bounded dynamic elaboration escape hatch** rather than claiming runtime graph generation is universally wrong;
5. add an **execution-definition compatibility/migration record** for explicit continuation under a newer definition rather than relying only on a new graph-instance parent pointer;
6. record enough cache/reuse explanation state that `--why` can distinguish declared-input identity, environment/runtime identity, policy bypass, treatment/fault bypass, and evidence-vs-exact reuse.

These are refinements of the current architecture, not a reason to replace it with a Temporal-style replay engine, a Nix-style universal purity discipline, or a mutable shared-state agent runtime.

---

## 1. Methodology and source policy

### Unit of comparison

The unit of analysis is a **failure mode**, not a product. Systems are included only when they expose a mechanism that bears on an architecture-critical GIWRI decision.

For each row this study records:

- concrete mechanism;
- assumptions;
- persisted state;
- benefit;
- user/system complexity;
- secondary failure modes;
- suitability for nondeterministic agentic work;
- GIWRI decision: **adopt**, **adapt**, **reject**, or **unresolved**;
- required invariant and `--why`/provenance behavior.

### Source policy

Claims are grounded in current official documentation, official repositories, or primary project documentation. Secondary commentary is excluded from semantic decisions.

Primary sources used in this pass include:

- Bazel, **Sandboxing**: https://bazel.build/docs/sandboxing
- Bazel, **Remote Caching**: https://bazel.build/remote/caching
- Buck2, **Dynamic Dependencies**: https://buck2.build/docs/rule_authors/dynamic_dependencies/
- Shake, **Why Shake / dynamic dependencies**: https://shakebuild.com/why and https://shakebuild.com/about
- Nix Reference Manual, **Store Derivation and Deriving Path**: https://releases.nixos.org/nix/nix-2.34.8/manual/store/derivation/index.html
- Temporal documentation source, **Workflow Definition / Deterministic constraints**: https://github.com/temporalio/documentation/blob/main/docs/encyclopedia/workflow/workflow-definition.mdx
- Temporal documentation source, **Retry Policies**: https://github.com/temporalio/documentation/blob/main/docs/encyclopedia/retry-policies.mdx
- Temporal architecture, **Requirements and design decisions**: https://github.com/temporalio/temporal/blob/main/docs/architecture/README.md
- Temporal documentation source, **Event History**: https://github.com/temporalio/documentation/blob/main/docs/encyclopedia/event-history/event-history.mdx
- Nextflow training/reference, **Cache and resume / execution history**: https://training.nextflow.io/latest/nextflow_run/01_basics/ and https://www.nextflow.io/docs/latest/cli.html
- Snakemake, **FAQ / rerun reasoning**: https://snakemake.readthedocs.io/en/stable/project_info/faq.html
- Snakemake, **CLI / incomplete outputs and rerun triggers**: https://snakemake.readthedocs.io/en/stable/executing/cli.html
- Snakemake, **Rules / retries**: https://snakemake.readthedocs.io/en/stable/snakefiles/rules.html
- Airflow, **Dynamic Task Mapping**: https://airflow.apache.org/docs/apache-airflow/stable/authoring-and-scheduling/dynamic-task-mapping.html
- Airflow, **Tasks / retry policies**: https://airflow.apache.org/docs/apache-airflow/stable/core-concepts/tasks.html
- Airflow Task SDK, **Deferred vs Async Operators**: https://airflow.apache.org/docs/task-sdk/stable/deferred-vs-async-operators.html
- Argo Workflows, **Field Reference / retry, suspend, memoize, synchronization**: https://argo-workflows.readthedocs.io/en/latest/fields/
- Argo Workflows, **Retries**: https://argo-workflows.readthedocs.io/en/latest/walk-through/retrying-failed-or-errored-steps/
- Argo Workflows, **Step Level Memoization**: https://argo-workflows.readthedocs.io/en/release-3.7/memoization/
- LangGraph, **Persistence**: https://docs.langchain.com/oss/python/langgraph/persistence
- LangGraph, **Interrupts**: https://docs.langchain.com/oss/python/langgraph/interrupts
- LangGraph, **Subgraphs**: https://docs.langchain.com/oss/python/langgraph/use-subgraphs

This is an architecture-freeze pass, not an exhaustive product review. CWL/WDL/Cromwell and Prefect did not expose a uniquely architecture-changing mechanism in the first pass beyond patterns already represented by the systems above; they remain useful validation targets before publication-quality completion.

---

## 2. Synthesized failure-mode matrix

| Failure mode | Mechanisms observed | Trade-off exposed | GIWRI decision |
|---|---|---|---|
| Undeclared input makes reuse unsound | Bazel declared inputs + sandbox; Nix derivation inputs; Snakemake rerun metadata | Stronger reuse requires stronger modeled-world boundary | **ADAPT** — exact reuse only under declared contract; private view + optional restriction/audit; never imply universal hermeticity |
| Purity discipline becomes costlier than work | Nix/Bazel favor constrained action worlds; agent/API work violates them naturally | Purity improves substitution but can make LLM/network/hardware workflows unnatural | **REJECT universal purity**; retain explicit capabilities/effects + `reuse=never/evidence/exact` |
| Durable replay requires deterministic control code | Temporal event-sourced replay; nondeterminism moved to Activities | Excellent durable control, but workflow-code evolution and nondeterminism become constrained | **REJECT as kernel model**; preserve arbitrary-action attempt boundaries instead |
| Crash causes ambiguous success | Temporal persists Commands/Events; Snakemake tracks incomplete outputs; GIWRI proposes transactional publication | Need an authoritative boundary stronger than process exit | **ADOPT/strengthen** explicit multi-phase record evidence |
| Retry duplicates side effects | Temporal Activities expected idempotent or non-retryable; LangGraph warns pre-interrupt effects must be idempotent; Airflow/Argo retry task/container | At-least-once retry cannot infer whether external effect happened before timeout/crash | **ADAPT** effect contracts must declare dedupe/idempotency/compensation or `retry=unsafe/never`; record ambiguity |
| Retry and semantic recurrence become conflated | Temporal Activity retry occurs beneath deterministic workflow state; Airflow/Argo retries stay task-local | Retrying physical execution is conceptually different from revisiting logical workflow stage | **ADOPT current GIWRI retry vs revenance split** |
| Same inputs intentionally need new stochastic result | Build caches assume substitution when identity matches; agent systems rerun LLM nodes | Cache identity is not equivalent to “should execute again” | **ADOPT** substitution policy independent of semantic input identity |
| Prior failure should inform next attempt without substituting | LangGraph shared/checkpoint state can carry history; conventional caches only substitute | Evidence flow and reuse are orthogonal | **ADOPT current separation**; make selected prior-evidence bindings explicit in provenance |
| Valid negative result mistaken for execution failure | Airflow/Argo largely expose task status/exit/error classes; graph systems branch on state/result | Domain-negative answer can mean action executed correctly | **ADOPT** execution failure / contract failure / declared semantic outcome layers |
| Partial wide run repeats completed work | Nextflow `-resume`; LangGraph pending writes; Airflow mapped task instances; Argo retry failed steps | Durable smallest-useful unit determines selective resume quality | **ADOPT** durable per-activation record and wake-list reconstruction |
| Runtime graph mutation damages stable experimental identity | Airflow dynamic mapping creates task instances from upstream output; Buck2/Shake permit bounded dynamic dependency discovery | Dynamic expansion is powerful, but authored “possible graph” becomes data-dependent or partially latent | **ADAPT** keep static elaborated graph for V1/EAGE, but reserve future bounded dynamic elaboration with explicit expansion events |
| Human wait occupies worker | Airflow deferred operators release worker slot; Argo suspend; LangGraph checkpoint+interrupt | Suspension state should be durable and separate from worker lifetime | **ADOPT** dedicated Vigil; no arbitrary process held open |
| Definition changes while execution persists | Temporal replay makes many code changes unsafe unless version-compatible; GIWRI pins exact definition | Durable execution must not silently reinterpret old history under new code | **ADOPT pinning** + add explicit migration/fork compatibility record |
| Mutable shared state creates hidden coupling | LangGraph per-thread state can conflict under parallel calls; build systems isolate action views | Shared state is convenient but creates concurrency/history ambiguity | **ADOPT current law:** immutable shared, mutable private, shared mutable explicit effect |
| Cache policy silently overrides experiment treatment | Build/memoization mechanisms reuse when keys match; Argo explicitly trusts user memoization key and notes purity is not enforced | Experimental overlays must participate in execution identity or force bypass | **ADOPT** treatment/fault identity must affect reuse decision and provenance |
| History is too weak to explain rerun/skip | Bazel exposes cache-hit diagnostics; Snakemake reports rerun reason; Nextflow logs sessions/revisions | Incrementality without explanations is operationally hostile and scientifically weak | **ADOPT/strengthen** Mori's Index / `--why` as authoritative, typed reason chain |

---

## 3. Architecture-critical case studies

### 3.1 Declared dependency identity and sandboxing — Bazel

**Failure mode:** an action reads undeclared file/environment state, then an incremental or shared-cache result is reused incorrectly.

**Mechanism:** Bazel actions declare inputs and outputs; sandboxed execution constructs an execution root containing known inputs and restricts writes. Bazel's documentation explicitly states that undeclared inputs can make incremental builds incorrect and can poison shared remote-cache entries. The remote cache separates an action cache mapping action hashes to result metadata from a content-addressable store of outputs.

**Persisted/identified state:** declared action inputs, command/environment identity sufficient for action hashing, result metadata, CAS output blobs.

**Benefit:** strong exact-substitution semantics where action identity adequately captures reality.

**Cost/secondary failures:** sandbox setup cost; tool-local caches can be disabled; platform sandbox capabilities vary; Bazel itself notes that sandboxing does not magically hide all host state. Soundness still depends on the declaration/enforcement boundary.

**Agentic suitability:** excellent for compilers/renderers/tests with controllable inputs; poor as a universal assumption for LLM/network/device work.

**GIWRI decision: ADAPT.** Retain declared semantic inputs, private execution views, capability/effect declarations, and optional restriction/audit. Exact reuse must remain an explicit contract claim. Generic shell/agent actions default to non-reuse.

**Required invariant:** no action receives engine-authoritative storage or undeclared durable workflow artifacts merely because they are physically reachable on the host.

**Required `--why`:** state which declared semantic identity matched or changed; which runtime/tool/environment dimensions entered the decision; whether exact reuse was allowed, bypassed, or rejected because of policy/treatment.

### 3.2 Purity and immutable derivations — Nix

**Failure mode:** environmental state leaks into build identity and makes outputs irreproducible.

**Mechanism:** Nix derivations specify executable plus precisely defined inputs and produce immutable store objects. This yields a strong model of immutable references and reproducible derivation identity.

**Benefit:** excellent provenance and substitutability for workloads that fit the derivation model.

**Cost:** the closer a workflow gets to mutable external services, clocks, devices, stochastic models, or interactive state, the more scaffolding is required to force those influences into a derivation-compatible form.

**GIWRI decision: ADOPT immutable identity, REJECT universal purity.** GIWRI should borrow Nix-like content identity and immutable ancestry without requiring all useful agentic work to masquerade as a pure function.

### 3.3 Deterministic replay — Temporal

**Failure mode:** a scheduler/worker crash loses in-memory workflow state.

**Mechanism:** Temporal persists an append-only Workflow Execution Event History. Workflow code is replayed to reconstruct state; therefore Workflow Definitions must emit the same sequence of Commands for the same history. Nondeterministic and side-effecting operations are placed in Activities, whose results are recorded and which have retry policies.

Temporal's own architecture summary states the bargain clearly: workflow code must be deterministic/no-side-effect, while activity code must be idempotent or non-retryable.

**Benefit:** extremely strong durable control flow, including recovery after process loss without requiring a user-authored checkpoint after every local variable update.

**Cost/secondary failure mode:** workflow implementation evolution is constrained by replay compatibility; arbitrary LLM/API/device operations cannot live directly in replayed workflow code; developers must understand Workflow-vs-Activity semantics.

**Agentic suitability:** excellent as orchestration around nondeterministic Activities; less natural as the semantic model for an engine whose *nodes themselves* are heterogeneous arbitrary work and whose research goal requires preserving attempt-level evidence rather than replaying away physical execution boundaries.

**GIWRI decision: REJECT deterministic workflow replay as kernel model.** GIWRI should persist explicit activation/attempt/control facts and reconstruct readiness from recorded history instead.

**Required invariant:** recovery never requires re-executing arbitrary node code merely to rediscover scheduler state.

**Design pressure:** GIWRI must compensate for rejecting replay by recording enough explicit control state and record facts to resume without ambiguity.

### 3.4 Retry, idempotency, and ambiguous effects — Temporal, Airflow, Argo, LangGraph

**Failure mode:** an action performs an external effect, loses acknowledgement, then retry duplicates the effect.

**Mechanisms:**

- Temporal makes Activities retryable by default and documents the expectation that Activities be idempotent or made non-retryable where appropriate.
- Airflow supports task retry counts and current per-exception retry policies; the mechanism can decide retry/fail based on failure class but does not know whether an arbitrary external effect actually happened.
- Argo provides retry policies, conditional expressions, backoff, and transient-error policies at node/container level.
- LangGraph interrupts persist state, but resumption restarts the entire node from the beginning; its official documentation explicitly warns that side effects before an interrupt must be idempotent.

**Cross-system conclusion:** retry classification and side-effect safety are separate problems. No scheduler can infer exactly-once external-world semantics from process status alone.

**GIWRI decision: ADAPT AND STRENGTHEN.** Keep retries activation-local, but make effect safety a first-class declared contract dimension.

Recommended pre-freeze representation needs room for:

```text
effect resource identity
attempt identity
idempotency/deduplication key or strategy (optional)
compensation declaration/reference (optional)
effect observation state:
  not_started | attempted | confirmed | failed | unknown
retry safety:
  safe | requires_dedupe | requires_compensation | unsafe | unknown
```

These exact enum names need not be frozen, but the record shape must represent the facts.

**Required invariant:** `timeout` or process death after an external call may produce **unknown effect state**, not a false assertion that nothing happened.

**Required `--why`:** a retry explanation should identify prior failure class, retry policy, attempt number, and effect-safety basis.

### 3.5 Selective resume — Nextflow, Snakemake, LangGraph

**Failure mode:** long/wide computation is interrupted after many independent units have succeeded.

**Mechanisms:**

- Nextflow `-resume` reuses prior successful processes whose code/settings/inputs produce the same task identity and points to existing work directories/cache history.
- Snakemake records output/provenance metadata, marks incomplete outputs, and can selectively rerun incomplete jobs; rerun decisions also consider code, params, inputs, software environment, mtime/checksum policy.
- LangGraph checkpointing persists state per step and preserves pending writes from successful nodes in a superstep if another node fails, avoiding re-running already successful peers on resume.

**Benefit:** interruption does not erase completed work.

**Secondary failure:** physical cache/work-directory cleanup can destroy resumability in Nextflow; mutable output timestamps and metadata policies can complicate causal explanation in file-oriented systems.

**GIWRI decision: ADOPT current activation-level durability.** A recorded semantic activation should survive scheduler/process interruption independent of a live continuation. Replanning reconstructs unresolved work.

**Required invariant:** a physical Waking that dies before authoritative record cannot appear as a resolved activation merely because files exist.

**Required provenance:** distinguish `executed-and-recorded`, `exactly-reused`, `evidence-reused`, `attempt-failed`, and `attempt-interrupted/unresolved`.

### 3.6 Static versus dynamically elaborated topology — Airflow, Buck2, Shake

**Failure mode:** the system cannot know the full execution topology until it inspects produced data.

**Mechanisms:**

- Airflow Dynamic Task Mapping creates a runtime number of task instances from upstream result values.
- Buck2 `dynamic_output` permits restricted dynamic dependencies based on produced artifact contents while deliberately limiting the mechanism's power.
- Shake's monadic dependencies allow additional dependencies to be discovered after prior dependencies are built and inspected.

**Benefits:** natural expression of data-dependent fan-out and dependency discovery; avoids forcing users to precompute every cardinality/dependency outside the workflow system.

**Costs for EAGE:** the authored graph is no longer a complete enumeration of possible activations before execution. Graph cardinality and even dependency edges can become observations produced during the run, complicating cohort comparison, coverage denominators, treatment assignment, and stable authored-vs-realized topology analysis.

**GIWRI decision: ADAPT.** Keep the current law for V1/EAGE:

> **Configuration may elaborate the graph. Execution may only traverse it.**

But weaken any claim that runtime elaboration is inherently bad. Reserve a future explicit **dynamic elaboration event** model in which a declared expander may add bounded instances/edges under a versioned rule, with the expansion itself becoming immutable provenance.

This is an **escape hatch**, not a V1 requirement.

**Architecture-freeze requirement:** persisted graph-instance identity should not assume forever that “canonical elaborated graph” can only have one pre-execution snapshot. Reserve a versioned representation capable of later expressing `initial elaborated graph + immutable expansion events` without redefining activation identity.

### 3.7 Mutable shared graph state — LangGraph

**Failure mode:** convenient shared thread/subgraph memory introduces hidden coupling and parallel checkpoint conflicts.

**Mechanism:** LangGraph persists graph state as checkpoints organized into threads and namespaces. Per-thread subgraphs accumulate state across calls, but official documentation notes that parallel calls to the same per-thread subgraph conflict because they write the same checkpoint namespace; users must restrict parallel calls or use per-invocation state instead.

**GIWRI decision: ADOPT current state law.** Immutable shared state plus private mutable descendants should remain the ordinary artifact model. Shared mutable external reality remains an explicit effect/resource.

This is a deliberate ergonomics trade: GIWRI gives up some “one mutable state object” convenience to make branch isolation, provenance, fan-out, and experimental ancestry explicit.

### 3.8 Human waiting — Airflow, Argo, LangGraph

**Failure mode:** waiting for a person or long external event consumes worker resources or relies on an in-memory process.

**Mechanisms:** Airflow deferrable operators release worker slots during long waits; Argo supports suspend templates; LangGraph checkpoints state on interrupt and resumes later.

**GIWRI decision: ADOPT dedicated Vigil semantics.** Human waiting should record upstream state and release execution resources. GIWRI should *not* emulate LangGraph's “resume inside arbitrary node function” because that brings node-reexecution/idempotency semantics into the generic shell-action model.

### 3.9 Definition evolution during durable execution — Temporal and GIWRI

**Failure mode:** code changes while old executions are suspended or recoverable.

**Temporal mechanism:** because old Event Histories replay against current Workflow Definition code, incompatible command-sequence changes produce nondeterminism errors; Temporal requires compatible evolution/versioning practices.

**GIWRI current mechanism:** graph instance pins exact normalized definition and elaborated graph; continuation under newer definition is intended to be an explicit migration/fork.

**GIWRI decision: ADOPT pinning, STRENGTHEN migration evidence.** Add a durable relationship capable of saying:

```text
old graph instance / suspended frontier
  --explicit migration under policy X-->
new graph instance pinned to definition revision Y
```

The engine need not define semantic equivalence. It must preserve that this was an explicit change of governing definition rather than ordinary resume.

### 3.10 Cache/memoization versus experiment treatments — Bazel, Argo

**Failure mode:** a treatment is declared but a clean cached result substitutes for the work that was supposed to experience the treatment.

**Mechanisms:** build caches use action identity; Argo memoization uses an explicit user-provided key and documentation states that memoization was designed for pure steps but purity is not enforced.

**GIWRI decision: ADOPT current overlay rule and strengthen reason recording.** Treatment/fault context must either enter exact-reuse identity or explicitly force no substitution for affected activations.

**Required invariant:** an activation selected for a runtime fault cannot silently resolve from an untreated exact result unless the treatment definition explicitly declares reuse as part of the treatment.

**Required `--why`:** report `reuse bypassed: treatment <id> requires physical execution` or equivalent structured reason.

---

## 4. Explicit GIWRI design decisions

### Adopt

1. **Immutable content/artifact identity** inspired by build/Nix systems.
2. **Private execution views** as the ordinary mutation model.
3. **Declared inputs, capabilities, effects, runtime dependencies, and reuse policy** as separate contract dimensions.
4. **Per-activation durable completion** sufficient for selective resume.
5. **Retry-local attempt history** with retries distinct from semantic revisits/revenance.
6. **Dedicated durable suspension nodes** rather than retaining arbitrary worker processes.
7. **Exact definition revision pinning** for every graph instance.
8. **Typed rerun/reuse explanations** as authoritative execution evidence.
9. **Failure/negative-outcome distinction** beyond raw process exit code.
10. **Raw observation retention with derived metrics recomputed later.**

### Adapt

1. **Sandbox/hermeticity:** use as evidence-strengthening/reuse-protection mechanism, not universal worldview.
2. **Caching:** exact substitution only when contract justifies it; stochastic nodes may intentionally execute on identical semantic input.
3. **Dynamic dependencies/mapping:** keep outside V1 execution topology, but reserve future explicit, provenance-bearing bounded expansion.
4. **Retry policy:** make failure classification configurable while adding effect-safety/idempotency evidence.
5. **Resume:** reconstruct from recorded semantic activation records, not solely filesystem presence/work-directory cache.
6. **Definition migration:** explicit fork/migration event rather than replay-compatible hot replacement.

### Reject

1. **Universal deterministic workflow replay** as the generic GIWRI kernel model.
2. **Universal purity/hermeticity prerequisite** for useful agentic work.
3. **One mutable shared graph-state object** as the default communication/state model.
4. **Process exit code as workflow semantic outcome.**
5. **Automatic retry of arbitrary external effects without declared safety basis.**
6. **Cache hit as sufficient explanation of why work did not execute.**

### Unresolved

1. Exact durable representation for effect-attempt/effect-confirmation/ambiguity evidence.
2. Whether V1 effect contracts should expose idempotency key material directly or a generic deduplication-strategy reference.
3. Exact record protocol between artifact-store publication and execution/provenance record record.
4. Whether future dynamic expansion may create only new activation instances of predeclared templates or also new dependency/control edges.
5. How much best-effort access tracing belongs in V1 versus a later contract-audit tool.
6. Whether successful exact-reuse records should materialize a new activation-resolution fact every time or reference a reusable substitution observation through a lighter record.

---

## 5. Required invariants before schema freeze

### I1 — Attempt identity and semantic activation identity are distinct

Every physical Waking/attempt belongs to one semantic activation. Retries create new attempts, not new semantic activations. Revenance creates a new activation, which may or may not create a physical Waking.

### I2 — Process completion is not record

The durable model must distinguish at least:

```text
execution started
execution process ended
result contract validated
outputs prepared
outputs durably published
activation resolution recorded
external effect status known/unknown
```

An implementation may collapse phases transactionally where safe, but the semantics must not make “exit 0” synonymous with authoritative success.

### I3 — External effect uncertainty is representable

If the process dies after issuing a remote mutation but before confirmation, the engine may know only that an effect was **attempted with unknown completion**. The schema must represent this without inventing success or non-occurrence.

### I4 — Retry safety is explicit

Retryable failure class alone is insufficient for side-effecting work. The effective contract must state whether retry safety derives from no external effect, idempotency/deduplication, compensation, or explicit acceptance of duplicate risk.

### I5 — Reuse identity and execution policy are distinct

Equivalent declared semantic inputs do not force exact substitution. `reuse=never` remains valid for stochastic sampling; prior failed evidence may be supplied independently of substitution.

### I6 — Treatment context cannot disappear behind cache

Fault/treatment identity is part of the reasoned execution context. A treatment may modify reuse identity or force execution; either choice must be observable.

### I7 — Resume is derived from authoritative records

Filesystem debris is evidence, not completion. Wake-list reconstruction uses recorded activation-resolution history under the pinned graph instance.

### I8 — Definition pinning is immutable

Ordinary resume always uses the definition revision/elaborated graph governing the existing graph instance. A change of definition is an explicit fork/migration.

### I9 — Dynamic future elaboration, if added, is historical evidence

If GIWRI later permits data-driven expansion, the expansion must be a typed immutable event whose inputs/rule/created identities are reproducible and queryable. It must not be invisible scheduler mutation.

### I10 — `--why` reasons are typed facts, not reconstructed log prose

At minimum GIWRI must be able to explain:

- why an activation existed;
- why it became ready;
- why it executed versus reused;
- why a particular prior result was or was not eligible;
- why a retry occurred;
- why a control edge was selected;
- why resume considered an activation resolved/unresolved;
- why treatment/fault policy changed normal reuse/execution behavior.

---

## 6. Provenance and `--why` requirements

The failure-mode comparison strengthens the case that `--why` is part of the semantic architecture rather than a UI feature.

Recommended reason graph dimensions include:

```text
ActivationReason
  Requested | Dependency | ControlTraversal | Revenance | DynamicExpansion(future)

ExecutionResolution
  Executed(attempt_id)
  ReusedExact(source_resolution_id)
  ReusedEvidence(policy, source_observations)
  Waiting(gate/input)
  Unresolved

AttemptReason
  Initial
  Retry(prior_attempt, failure_class, policy_rule)

ReuseDecision
  Eligible(identity_basis)
  Rejected(input_change | runtime_change | policy | treatment | age | audit)
  Bypassed(reuse_never | forced_execution | fault_treatment)

AuthorityState
  Running | ProcessEnded | ContractValidated | Publishing | Recorded | Abandoned

EffectEvidence
  None | Attempted | Confirmed | Failed | Unknown
```

These are conceptual categories, not a schema proposal. The freeze requirement is that the durable model can answer the corresponding questions without parsing arbitrary logs.

---

## 7. What other systems teach GIWRI not to copy blindly

### Temporal's strongest property has a price

Temporal can recover rich in-memory control state because it requires replay-deterministic Workflow code. That is a superb design for its target domain. Copying it into GIWRI would make arbitrary agentic/nondeterministic actions awkward or force a sharp Workflow/Activity split to become GIWRI's ontology. GIWRI should instead pay the storage cost of richer explicit execution records.

### Build-system cache soundness has a price

Bazel/Nix get strong substitution by narrowing the modeled action world. GIWRI should take the discipline where it is cheap and useful, while explicitly downgrading claims when ambient reality is part of the task.

### Mutable checkpoint state has a price

LangGraph makes conversational/agent state convenient, but parallel persistent subgraph calls can conflict and interrupt resumption can re-run code in a node. GIWRI's immutable/private state model is less convenient for conversational programming but substantially cleaner for branch experiments, lineage, replay-free resume, and causal evidence.

### Runtime mapping has a price

Airflow/Shake/Buck2 demonstrate that dynamic expansion/dependency discovery solves real workloads. GIWRI's static-topology law should therefore be understood as an **experimental-inspectability trade**, not a universal workflow truth. V1 should keep it; the persisted identities should not make a later explicit expansion model impossible.

### File/work-directory resume has a price

Nextflow and Snakemake demonstrate the enormous practical value of reuse/resume, but also how physical work directories, file metadata, and cleanup become entangled with resumability. GIWRI's logical immutable artifact identity and authoritative resolution records should intentionally separate physical retention from semantic completion.

---

## 8. Unresolved architecture questions

### Q1 — Exactly-once is impossible to infer across arbitrary external effects; what contract does GIWRI promise instead?

Recommended direction: explicitly promise **at-most-once physical attempt only where configured**, **at-least-once retry where safe**, and no generic exactly-once external-world guarantee. Expose effect ambiguity and deduplication/idempotency evidence.

### Q2 — What is the atomic record unit?

The storage architecture needs one precise answer for the relationship among:

- durable output objects;
- artifact-tree publication;
- attempt outcome;
- activation resolution;
- event/provenance record.

A crash at every boundary should have a defined recovery interpretation.

### Q3 — How much dynamic topology should future GIWRI permit?

Do not reopen the V1 static graph. Reserve enough identity/versioning space to later support bounded expansion if real workloads demonstrate necessity.

### Q4 — What is the minimum effect contract?

**Superseded architecture note (2026-08-29):** the generic path-shaped `effect` binding identified here was rejected before schema freeze. Waking external-effect authority is now separate from filesystem bindings and is introduced through concrete capabilities or typed interfaces; persistent filesystem mutation crosses through Capture/Publish. For each future typed effect interface, decide which durable facts are necessary for retries and explainability — for example interface/resource identity, authority extent, confirmation state, or adapter-specific reconciliation evidence — without assuming a generic filesystem path or generic operation taxonomy. See [`effect-authority-semantics.md`](../effect-authority-semantics.md).

### Q5 — What does `Evidence` reuse mean across time/environment drift?

The architecture already distinguishes evidence reuse from exact reuse. A policy needs durable identity/versioning so later analysis knows *which policy* declared a prior observation sufficient and under which environment/cohort.

### Q6 — How are definition migrations represented?

A migration should be more informative than “new graph instance happened after old graph instance.” Reserve a typed causal relationship between prior suspended frontier, migration decision, target definition revision, and new instance.

---

## 9. Reference Rituals strengthened by this research

The existing plan's reference workflows remain appropriate. The comparison suggests adding or sharpening the following fixtures before architecture freeze:

1. **Ambiguous external effect** — remote endpoint records mutation then connection dies before response; GIWRI records `unknown` rather than blindly retrying.
2. **Idempotency-key retry** — same case with declared dedupe key; retry safely resolves same external operation.
3. **Crash matrix** — inject crash after process exit, after validation, during CAS publication, after publication before activation record, and after record; each state has one defined resume interpretation.
4. **Treatment reuse bypass** — exact-compatible clean result exists but fault treatment requires execution; `--why` names the treatment.
5. **Definition migration** — suspended instance is explicitly forked onto a newer Ritual revision, preserving old frontier and migration reason.
6. **Runtime expansion placeholder** — a conformance fixture for the *absence* of execution-time expansion in V1 plus reserved protocol compatibility test ensuring future expansion records would not collide with activation identity.

---

## 10. Architecture Freeze Impact

### Retain without reopening

The primary-source comparison strongly supports these existing GIWRI commitments:

- **Boring execution kernel, rich immutable evidence.**
- **Preserve observations; recompute interpretations.**
- semantic opacity to node purpose;
- artifact DAG acyclic; workflow recurrence represented separately;
- activation / Waking / retry / revenance distinction;
- substitution policy separate from prior-evidence availability;
- exact / evidence / never reuse distinction;
- immutable shared state, private mutable descendants, explicit shared mutable effects;
- graph instance pinned to exact definition revision and elaborated graph;
- partial resume as reconstruction from recorded history;
- dedicated durable human gates rather than suspended arbitrary worker processes;
- fault campaigns/treatments as execution overlays with provenance;
- engine-private CAS/provenance/reclamation authority;
- typed `--why`/provenance as a first-class product requirement.

### Change or strengthen before implementation proceeds past the skeleton

#### A. Add effect ambiguity/idempotency to the durable semantic model

Current `effect` semantics correctly mark shared mutable external reality, but the failure matrix shows that retry correctness requires more than resource exclusion. The durable architecture must represent whether an effect was attempted, confirmed, failed, or is unknown and what makes a retry safe.

**Freeze impact: HIGH.** Record-shape issue.

#### B. Define the activation record protocol explicitly

“Transactional output publication” is not yet enough. The architecture should specify the crash interpretation across execution completion, validation, CAS publication, and activation/provenance record.

**Freeze impact: HIGH.** Direct persistence/recovery issue.

#### C. Reserve future explicit dynamic elaboration

Do not implement runtime graph mutation in V1. However, mature systems show legitimate workloads for data-dependent dependency/fan-out discovery. Avoid a schema assumption that makes later provenance-bearing expansion impossible.

**Freeze impact: MEDIUM.** Identity/versioning reservation, not V1 feature.

#### D. Add explicit definition-migration causality

Current pin/fork semantics are correct. Reserve a durable migration relationship so a later analysis can distinguish intentional version transition from unrelated new execution.

**Freeze impact: MEDIUM.** Provenance/identity reservation.

#### E. Make reuse-decision evidence more structured

The cache/reuse reason model should explicitly encode treatment bypass, contract policy, runtime/environment mismatch, and exact-vs-evidence semantics.

**Freeze impact: MEDIUM-HIGH.** Needed for both operational trust and EAGE research.

### Reopen only if later evidence demands it

- static topology / dynamic traversal as V1 rule;
- no universal deterministic replay;
- no universal purity requirement;
- private-state-first filesystem algebra;
- local-first execution kernel rather than distributed control plane.

The tooling comparison did not uncover a mechanism whose benefits clearly outweigh these choices for GIWRI's intended empirical-agentic workload. They should remain explicit trade-offs rather than claims of universal superiority.

---

## Final architecture-freeze recommendation

GIWRI is **not yet ready for durable schema freeze**, but the reason is now narrower than “more architecture thinking is needed.”

Before freeze, reconcile the existing persistence checklist with five additional concrete requirements surfaced here:

1. effect attempt/confirmation/ambiguity evidence;
2. retry idempotency/deduplication/compensation contract representation;
3. explicit activation/output/provenance record-phase recovery semantics;
4. future-compatible provenance-bearing dynamic-expansion reservation;
5. explicit definition-migration and structured reuse-decision causality.

Once those are answered at record level, the architecture has survived comparison against the dominant scars of build systems, scientific workflows, durable replay engines, Kubernetes orchestrators, and agent checkpoint runtimes.

The resulting GIWRI trade can then be stated plainly:

> **GIWRI gives up universal purity, deterministic workflow replay, and implicit shared mutable state in exchange for a generic nondeterministic action model with explicit identity, private state, conservative reuse, durable attempt boundaries, rich immutable evidence, and experimentally inspectable control semantics.**

That is a coherent systems position. The remaining work is to make its hardest consequences explicit before the first durable schema makes them expensive to change.
