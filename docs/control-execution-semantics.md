# Control and execution semantic commitments

**Version boundary:** The producer-directed control and routing described here
are historical for consumer-declared admission. The owner-approved
[consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md)
supersedes those rules for the planned 0.6 surface, as further amended by
[conditional outcome sets and causal eligibility](conditional-outcomes-and-causal-eligibility.md).
The currently implemented 0.5.1 surface and its historical records retain
their existing meaning until the cutover; neither document claims that 0.6
execution is available today.

This document records semantic decisions that should survive independent of eventual Ritual authoring syntax. It is intentionally **pre-format**: field names and TOML representation remain open, but these behaviors should not be re-decided accidentally as surface-syntax questions.

These commitments complement [`technical-spec.md`](technical-spec.md), [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md), [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md), [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md), [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md), [`workflow-definition-lineage.md`](workflow-definition-lineage.md), [`decentralized-project-state.md`](decentralized-project-state.md), [`effect-authority-semantics.md`](effect-authority-semantics.md), and [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md).

## Boring execution kernel, rich immutable evidence

GIWRI's execution kernel should remain deliberately boring and independent of higher-level analysis.

The kernel executes a pinned graph definition, resolves activations, assigns physical Wakings, enforces declared execution/control semantics, manages private state, preserves eligible immutable values, and records authoritative execution facts. It should not calculate path entropy, decide whether a retry budget is statistically justified, compare graph architectures, fit a simulator, or optimize a Ritual from historical evidence.

> **The kernel records facts. Higher layers interpret them.**

Where practical, a graph instance and its activation/attempt history should retain or reference enough immutable information to reconstruct:

- exact definition revision and elaborated graph;
- normalized effective execution configuration;
- declared inputs, private filesystem bindings, resources, effective Waking external-effect authority, reuse/retry policy, and result contract;
- exact resolved semantic input values for each Activation, or the exact immutable input facts that made resolution conflict;
- Activation, Waking, retry, revenance, and continuation identities;
- ready, queue, start, end, record, retry, reuse, block, and abandonment facts;
- structured outcome/failure class;
- preserved artifacts and retained failure evidence;
- resource/runtime/tool/environment identities where useful and safe;
- fault campaign/intervention evidence;
- control-edge traversal and reason.

> **Preserve observations; recompute interpretations.**

The authoritative execution facts recorded here participate in GIWRI's causal partial order. Their causal relationships come from explicit dataflow, continuation, expansion, attempt/result, and control provenance—not timestamp, UUID, scheduler, insertion, or merge order. Compatible replicas converge those facts by identity-preserving union as specified in `causal-history-and-convergence-semantics.md`.

Detailed provenance must not become indiscriminate environment capture. Secrets and credentials remain outside retained plaintext snapshots.

---

## Static declaration, dynamic traversal and declared multiplicity

The pinned definition declares executable templates, expansion sites, and permitted connectivity.

Runtime may traverse declared control and may instantiate finite mapped activations at declared expansion sites from preserved finite collections. Runtime may not introduce undeclared executable definitions or connectivity relations.

Artifact causality remains acyclic even where the control graph contains explicit bounded recurrence.

---

## Summons, Activations, Wakings, retries, and revenance

A **Summon** is a declared executable operation/template.

An **Activation** is one semantic execution obligation/visit to a Summon within a realized graph instance.

A **Waking** is one physical execution attempt for an Activation.

A **retry** is another Waking for the **same Activation** after a retry-eligible prior attempt outcome.

A **revenance** is a new Activation created when control flow returns to a Summon through declared recurrence.

> **Retries execute again. Revenances revisit.**

A retry cannot be satisfied by exact substitution because retry specifically means another physical attempt at the same unresolved Activation.

A revenance creates a new Activation and undergoes ordinary input resolution and reuse planning.

The realized provenance graph remains acyclic because each Activation and Waking has distinct historical identity even when control revisits one Summon.

### Every Waking is bounded work

No command Waking is authorized without fully resolved finite `EffectiveResourceCeilings`.

`EffectiveResourceCeilings` is the resource-ceiling sub-component of the existing effective Waking execution envelope. It is part of the attempt contract, not the Runtime. Omitted authored ceilings resolve from pinned execution resource policy; they do not become unlimited or executor-local defaults. An executor that cannot enforce the required ceilings refuses before payload launch rather than silently weakening or clamping them.

A retry is another physical attempt at the same Activation and therefore preserves the exact `EffectiveResourceCeilings`. Giving a retry a different ceiling is an execution-contract change, not ordinary retry behavior.

Configured ceilings, observed resource use, and a proven resource-limit terminal fact are distinct observations. GIWRI records a typed resource-limit cause only where the enforcement backend can establish it; application output such as stderr is not proof of the cause.

Per-Waking resource ceilings are independent from graph cardinality. Hard concurrent-execution limits belong to the **execution machine/host**, not to a workflow, Waking envelope, or Servitor identity. Their later design must be coordinated with Servitor scheduling policy so local and remotely managed execution both respect machine-owned admission. That design is intentionally deferred until the single-Waking ceiling model is complete. The full per-Waking semantics and generic-resource boundary are owned by [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md).

---

## Activation dataflow is immutable value routing

The CAS may contain many concurrent branch states. No Activation discovers ordinary graph inputs by searching for “latest,” by producer name, by pathname, or by object insertion order.

> **Data flows through the graph by immutable value reference.**

Before reuse planning or execution, each Activation attempts to construct one immutable resolved input set selected through its realized causal predecessors and declared sources. The incoming immutable values must compose into one coherent process-visible execution view. If they cannot, input resolution itself terminalizes the Activation as `input_conflicted`; no Waking exists.

The same logical/process path may therefore differ between Activations:

```text
Activation A17: /app -> TreeDigest R7
Activation A18: /app -> TreeDigest R12
```

`read` means immutable within one resolved execution view. It does not mean globally constant across graph execution.

A retry preserves the exact resolved input set of its Activation. New state recorded by other branches while the retry is pending does not flow into that retry.

A revenant Activation resolves inputs anew from its new causal position.

This ordering is frozen:

```text
causal predecessors resolve
        |
assemble declared immutable input projections
        |
        +-- contradictory -> input_conflicted, no ResolvedInputSet, no Waking
        |
        +-- coherent -> construct immutable ResolvedInputSet
                           |
                    construct effective Activation envelope
                           |
                    reuse/substitution decision
                           |
                           +-- substitute -> ActivationResolution, no Waking
                           |
                           +-- execute -> Waking(s) -> ActivationResolution
```

A cache/reuse decision never chooses which inputs an Activation receives, and a Waking never exists merely to discover that the immutable inputs contradict each other.

---

## Process I/O is provisional until terminalization

A command Waking may receive stdin from a declared immutable value and may capture stdout and stderr. These are process-boundary adapters around immutable graph values, not another source of authoritative execution state.

While the Waking is live, captured STDIO bytes are provisional observations. They do not resolve an Activation, satisfy an output slot, determine retry safety, or become a resume cursor.

For a **known successful** Waking, declared completed stdout/stderr captures may be preserved as immutable semantic values before the terminal facts that name them are recorded. Those values may then participate in the Waking result and eventual `ActivationResolution` through ordinary declared output slots.

For a **known failed** Waking, declared captures may instead be preserved as retained immutable failure evidence according to terminal persistence policy. As with other retained Waking evidence, their existence does not automatically make them downstream semantic input.

A Waking with no authoritative `WakingResult` remains ambiguous regardless of what partial stdout or stderr happens to have survived. Such partial capture may be kept as diagnostic evidence for failure logs and later analysis, but it cannot establish that the command completed, populate successful output slots, prove or disprove an external effect, or alter the effective `ambiguous_retry` decision.

**[Implemented 2026-09-05]** Three facts about that partial capture are now settled rather than left to an implementation's discretion.

**The drain is part of the attempt.** The engine creates each stream's endpoint before the payload launches and drains it with a bounded reader that lives beside the Waking's own supervisor, so the ceiling is enforced while the payload runs rather than measured after it stops. A stream that cannot be established is a refusal *before* launch — `capture_unenforceable` — rather than an attempt whose ceiling is unenforced.

**A Waking that loses observation while the engine is alive records a diagnostic fragment.** When the payload has ended but the engine cannot observe its outcome — a view it cannot walk, a value it cannot preserve — the attempt is `Unobserved` and no terminal fact is recorded, exactly as before. What is now additionally recorded, from the same error paths that produce that outcome, is a **`StdioFragment`**: whatever bytes the readers had, under an identity of its own that *references* the Waking. It never carries the Waking's own identity — two bodies under one identity is the same-identity/different-body integrity failure the persistence freeze forbids — and it is written outside the terminal-fate atomicity group, because there is no terminal fate to be atomic with. It is annotation and never control: recovery does not read it, no state transition consults it, and a history missing it resumes identically to one that has it. The precedent is `BoundaryFailure`, and the shape is deliberately the same.

**A Waking lost to engine death records nothing**, which is the ordinary case: the readers died with the engine, and there is nothing to write with. `why` says so from the capture modes the Waking itself recorded, rather than leaving a reader unable to tell "nothing survived" from "nothing was ever captured".

Recovery never attempts to continue the old process from captured I/O or other ephemeral process state. If policy permits another physical attempt, it is a new Waking of the same Activation and receives the Activation's exact immutable resolved input set from the beginning.

The normative graph-dataflow boundary, including the explicit non-goals of live inter-Waking pipes and mid-Waking process resume, is defined in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).

---

## Waking results and Activation resolutions are distinct

A `WakingResult` records the retained terminal facts from one physical attempt.

An `ActivationResolution` records the semantic values that resolve the current Activation for downstream control/dataflow.

An Activation may have multiple Wakings:

```text
Activation A
    Waking W0 -> retryable failure
    Waking W1 -> success

ActivationResolution A
    workspace -> R7
    report    -> Q4
    selected/result basis -> W1
```

Ordinary downstream dependencies consume Activation-resolution values. Retained evidence from W0 remains available as historical evidence but does not automatically become downstream input.

An `input_conflicted` Activation has neither an `ActivationResolution` nor a `WakingResult`: the contradiction is discovered while assembling immutable inputs, before physical execution is authorized. Its durable conflict fact records the incoming immutable values and projections that could not coexist.

---

## Execution identities are portable across replicas

Durable graph-instance, continuation, Activation, Waking, and related observation identities must survive copying and merging project state between machines.

Machine-local database row numbers, insertion order, process IDs, scheduler sequence numbers, and similar implementation details may be useful metadata but must not be the sole identity of mergeable history.

Copied observations preserve identity; independently executed work receives distinct observation identity even when content/fingerprints happen to match.

Every GraphInstance has explicit `ExecutionContinuation` ancestry. Concurrent resumes from one recorded frontier create distinct sibling continuations rather than being silently collapsed.

---

## Reuse, substitution, deduplication, and prior evidence are separate

GIWRI must support deterministic and nondeterministic work without forcing both into one purity model.

Three questions are distinct:

1. are two immutable values physically/content-identical and therefore deduplicable?
2. may a prior compatible recorded result substitute for current physical execution?
3. may prior results/evidence be exposed as semantic context to a fresh execution?

### Exact substitution

A prior compatible recorded result may resolve a new Activation without a Waking.

Compatibility is evaluated against the current Activation's resolved semantic values and effective execution contract, not merely against historical node identity or CAS presence.

A substituted Activation still receives a current-run `ActivationResolution` whose provenance records the historical substitution source. Downstream causality therefore remains through the current graph.

Exact substitution applies to a new Activation, including revenance. It does not apply to retry.

**[Stated 2026-09-05] What compatibility is, and what `--why` says about it.** Compatibility is equality of an **exact-reuse key**: one canonical digest over the Activation's process-visible execution contract — argv, the authored environment, the resolved inputs at their targets, the declared standard-input value, the declared result contract, the Runtime's secret requirements, the effective envelope, and the provider's own strong identity for the userspace realized — and over nothing else. `technical-spec.md` states the member list and each exclusion; the two that most change how a graph behaves are that secret *values* are outside the key and that physical mechanism is.

Eligibility is a property of the source as well as of the contract: a prior result may substitute only when its own Waking declared `reuse = "exact"`, ran under kernel-enforced isolation, resolved its Activation, and still has every slot value present in the store being asked.

Because reuse planning needs the provider's strong identity, it now runs **after** Runtime resolution rather than before it. The frozen ordering law is untouched — the decision still precedes any staged view, which is the thing the law is about — but two consequences are worth stating plainly: a substituted Activation still records honest `RuntimeResolution`/`RuntimeResolutionResult` facts, because real provider work happened; and a store holding a perfectly good prior result cannot substitute while the provider is unreachable.

`--why activation` answers from the recorded decision rather than by re-deriving one. A hit renders the source resolution it substituted from and how many distinct results were seen under that contract — a count above one is recorded evidence that the author's `exact` assertion was false, and every one of those facts is kept. A miss renders which eligibility test refused, in a closed vocabulary: `retry_attempt`, `weak_runtime_identity`, `no_source`, `source_unconfined`, `source_absent`. A Summon declaring `never` records no decision at all, and `--why` explains it from the resolved keyword and that absence — the two together are the whole answer, which is why no record is minted for it. The resolution itself says which kind of basis it has, so a reader never infers substitution from the shape of an identity.

### Always execute without prior evidence

Every semantic Activation executes even when its resolved inputs match earlier work. Prior attempts are not automatically exposed.

This supports independent stochastic replicates.

### Always execute with prior evidence

A new Activation executes, but selected historical evidence becomes an explicit declared input/evidence binding.

The evidence therefore participates in the effective execution envelope where it can change behavior.

> **CAS presence is not ambient context. Retained evidence flows only through explicit bindings.**

---

## Divergent branch state never merges implicitly

Two parallel descendants such as:

```text
        R0
       /  \
     R1    R2
```

remain distinct immutable states.

A downstream node may consume `R1` and `R2` separately, or an explicit merge/reconciliation computation may produce `R3`.

GIWRI must not combine state using completion order, last-writer-wins behavior, mutable pathname coincidence, or storage ordering.

> **Combining divergent state is computation. It is never implicit storage behavior.**

Coherent overlap during input materialization does not violate this law. Two incoming values may redundantly assert the same process-visible state at overlapping scopes; accepting that assertion creates no new semantic value and performs no reconciliation. If the assertions differ, input resolution conflicts instead of merging them.

---

## Execution failure, contract failure, input conflict, and declared outcomes

Process exit status is not sufficient to define workflow success/failure, and not every terminal Activation has a process outcome at all.

GIWRI distinguishes at least:

1. **Execution failure** — spawn failure, timeout, kill, resource exhaustion, infrastructure error, etc.
2. **Contract failure** — process ran but declared outputs/result contract were not satisfied.
3. **Input conflict** — the Activation was causally reached and its required incoming edges were activated, but the resolved immutable input projections cannot form one coherent execution view. This is discovered before reuse or Waking; no process ran.
4. **Declared semantic outcomes** — a successfully resolved Activation may establish zero or more ritual-authored labels whose meaning may be positive, negative, or incomparable. Several labels may simultaneously hold. The engine disposition remains singular.

A valid negative result is not necessarily failed execution. An input conflict is likewise not an engine crash or execution failure: it is a deterministic semantic outcome of the immutable values that reached the Activation.

The implemented 0.5.1 policy maps terminal disposition classes to producer-routed control edges, terminal graph state, and attention/human review. **Planned 0.6** instead evaluates consumer-authored admission predicates against authoritative dispositions and outcome-set membership. Retry applies to physical attempts; an `input_conflicted` Activation has no Waking to retry. Different inputs require a new Activation through ordinary control/revenance or an explicit recovery path.

GIWRI remains semantically opaque to domain meanings such as candidate, evaluator, or score.

---

## Planned 0.6: consumer-declared pull admission and guarded dataflow

For the intended 0.6 contract, a producer records one engine-defined terminal
disposition and, **only when resolved**, a canonical finite set of
ritual-authored outcome labels. A failed classifier is not a classifier
that selected an empty set. Multiple labels may co-hold on one completed
Activation. Exact-compatible substitution preserves the same result
classification under a current Activation identity; a source Waking may
not be replaced solely on artifact bytes while a selector contract differs.

Consumers independently declare `when` predicates and their source
requirements. Two consumers asking for different labels from the same
classifier can both admit. A single consumer's OR over multiple labels of
the same classifier is one atomic membership test and admits once, even
when more than one label holds. Independent-producer alternatives remain
subject to determinism/exclusivity validation.

A **conditionally required current-occurrence input** binds its presence
to a named label on a specific classifier in the consumer's scope visit.
After the classifier settles:

- **selected**: wait for the required producer's resolved slot from the
  *same visit*. Pending/failed/slotless results cannot be replaced by an
  earlier visit's output;
- **excluded**: pin `Absent` as an authoritative negative eligibility
  proof, citing the exact settled classifier fact. No Activation or Waking
  exists for the unadmitted conditional producer;
- **classifier failed or unsettled**: do not invent an empty set or infer
  non-selection from a missing producer record.

This does **not** alter the distinct contract for an explicitly ordinary
historical/optional input: its bounded causal walk may find an earlier
value within the reader's round. In recurrence the occurrence identity
includes every enclosing parent visit, so a nested loop's first visit of
a new parent round cannot see a prior parent's guarded source.

A join over statically declared conditional branches derives its finite
selected required set from their authoritative classifier facts. It waits
for all selected branches, pins proven absences for all excluded ones, and
does not maintain a push-driven branch counter. The immutable
`ResolvedInputSet` and `AdmissionDecision` must retain the classifier
fact identities and membership decisions underpinning their selection,
sufficient for replay, `--why`, and continuation-cut recovery.

**Evidence boundary.** The earlier 2026-11-12 reference-model head validated
three-visit selected/excluded/failed recurrence, nested visit reset,
all eight subsets of a three-branch fan-in, independent classifier
settlement-order invariance, and same-producer OR. Additional standalone
specimens now cover multi-label cohorts and mixed conditional
Expansion/Gather joins; these are **not** evidence of production runtime
behavior. The current consolidated PR carries real-binary tests as
conformance targets, not verified passes. Full exit/value classification,
canonical admission and outcome records, crash cuts, sibling continuation
isolation, exact reuse and `giwri why` proof reconstruction remain
production freeze gates in [persistence requirements](persistence-schema-freeze-requirements.md)
and the [candidate record protocol](conditional-admission-record-freeze.md).
Full semantics and the supported corpus are linked in
[conditional outcomes and eligibility](conditional-outcomes-and-causal-eligibility.md).

The following V1 material documents the **historical 0.5.1 producer-routed
implementation**. Its immutable projection and input-conflict laws survive,
but producer-directed edge activation, synthetic `skipped` downstream
Activations, and unqualified AND-joins must not be reintroduced as the
planned 0.6 control model.

---

## Edge activation policy and fan-in resolution — historical V1 (0.5.1)

### One derived dependency representation

A consumer-side dependency is represented by one derived producer→consumer relation, optionally carrying one or more value bindings into the consumer's declared targets. “Artifact-derived” and “order-only” describe whether a value binding is present; they are not separate edge classes with separate cycle, hashing, or diagnostic machinery.

The producer's **source mechanism** still matters. A Summon-produced dependency is disposition-routed by that Summon's effective output policy. A Gather-produced dependency carries an ordinary Gather slot value and becomes available when the Gather projection is recorded; Gather has no terminal disposition and no output policy. `project.capture` is instance-initial immutable state rather than a runtime producer edge at all.

The shared derived-relation representation therefore does **not** imply one universal readiness rule. It means graph identity and downstream dependency accounting do not invent parallel edge type systems merely because different producer kinds establish availability differently.

### Summon output policy activates Summon-produced edges

For a Summon producer, edge activation is a **producer-side declared output policy**, not a property of the edge or a consumer-side gating rule. When an Activation reaches a terminal disposition, its Summon's declared policy maps the closed disposition vocabulary (`resolved` / `execution_failed` / `contract_failed` / `input_conflicted` / `abandoned` / `skipped`, with typed detail classes as applicable) to the set of outgoing Summon-produced edges activated next: none (a declared halt or a dead-end leaf), one, or several (ordinary fan-out, including parallel dead-end branches such as an audit/logging spur).

“Producer-side” identifies the fact and authored policy used for routing; it does not give the Summon command or its worker authority to choose successors. The scheduler evaluates the pinned policy against the durable terminal facts and activates the declared edge set. A worker completion notification is not itself a routing decision.

The **default Summon policy** is: activate all outgoing Summon-produced edges on `resolved`, activate none otherwise.

A workflow-stopping outcome is a policy that activates nothing and declares a terminal graph state; always-continue is a policy that activates its Summon-produced edges on every semantically valid disposition class; conditional branching switches disposition classes to different edge sets. These are all the same mechanism.

**Envelope predicates are reserved, not V1.** The durable policy record shape must reserve switching on declared keys/values of a typed result envelope, with predicates that are deterministic, declared in the pinned definition, and evaluated only against recorded resolution values — never against retained Waking evidence. The predicate language itself is deliberately deferred with the rest of rich conditional control; V1 policies switch on disposition classes only.

A consumer whose Summon-produced incoming edge is not activated receives the ordinary `skipped` disposition through its own policy, so non-activation propagates by the same mechanism rather than a separate rule.

`input_conflicted` is a pre-Waking terminal disposition. Therefore a recovery edge activated by `input_conflicted` cannot obtain an ordinary `from` value or `evidence-from` value from the conflicted Activation itself: there is neither an `ActivationResolution` nor a triggering Waking. Recovery successors consume the conflicting operands through explicit bindings from their original producers (or, in a future schema, an explicitly declared engine-projected conflict value). An order-only policy edge from the conflicted Activation is sufficient to carry the control dependency.

Gather does not participate in this disposition-routing machinery. Once its authoritative population is terminal and the declared projection is recorded, its output slots are available to every declared consumer binding from that Gather. Gather cannot selectively activate one consumer and suppress another; any acceptance, branching, or winner-selection logic belongs in an ordinary downstream Summon.

### Fan-in is an AND-join over ordinary declared dependencies

A consumer with multiple incoming dependencies becomes eligible when **every** incoming dependency has been decided according to its producer mechanism. A Summon-produced dependency is decided by the predecessor Activation's effective policy; a Gather-produced value dependency is decided when the Gather projection is recorded and its declared slot becomes available. Any Summon-produced incoming edge decided as not activated makes the consumer `skipped` under the default V1 AND-join rule.

Multiple available incoming value bindings are assembled using the same target-path and materialization rules as any other Activation input regardless of whether their values came from Summon resolutions, retained failure evidence, Gather projections, or instance-initial project state. Fan-in does not introduce a second state-combination algebra.

Each immutable input binding contributes a deterministic **materialization projection** into the consumer's private execution view at its declared target. Those projections compose when one process-visible view can satisfy all of them simultaneously:

- bindings to disjoint target scopes coexist;
- overlapping bindings may coexist when every process-visible node in their intersection has the same kind and immutable content under both projections;
- multiple bindings of the same immutable value to the same target are the trivial exact-overlap case and converge when their access semantics are compatible;
- an ancestor tree and a narrower file/tree projection may therefore coexist when the narrower projection is exactly the state already present at that relative path in the ancestor projection;
- if one projection requires a node to be absent, have a different kind, or have different immutable content from another projection, the input set is contradictory.

Coherent overlap is **not** recursive union or implicit merge. GIWRI does not synthesize a new tree from partially disjoint changes merely because two tree inputs overlap. Two different trees bound at the same target contradict because their complete projections differ; if a workflow wants to preserve or reconcile divergent trees it binds them to distinct targets and runs explicit merge/reconciliation computation.

> **Fan-in waits for its predecessors and asks whether their declared immutable facts can all be true in one execution view. It never reconciles facts that disagree.**

When the projections are coherent, GIWRI records the ordinary `ResolvedInputSet` and proceeds to reuse planning. When they are contradictory, GIWRI records a typed input-resolution conflict and terminalizes the Activation as `input_conflicted` **before any Waking exists**. The conflict evidence preserves enough information to explain the contradiction, including the participating source references/source classes, target paths, access semantics, exact immutable values, and a deterministic overlap witness. A failed resolved-input set does not masquerade as a successfully constructed `ResolvedInputSet`.

This makes same-target or overlapping fan-in usable as a declarative agreement assertion. Agreement proceeds through ordinary materialization; disagreement routes through ordinary `input_conflicted` control policy when the author declares a recovery path. No separate equality node or fan-in `join_mode` is required.

### Evidence inputs — settled for V1

A declared input may bind **retained failure evidence** instead of a resolution value. The two source classes share ordinary input materialization once resolved, but they name deliberately different semantic authorities:

- an ordinary `from` input resolves a named slot against the producer's recorded `ActivationResolution` and is available only when that producer is `resolved`;
- an `evidence-from` input resolves the same slot vocabulary against the **retained evidence of the triggering failed Waking** and is available in V1 only when that producer is `execution_failed` or `contract_failed`.

The V1 availability matrix for Summon-produced value bindings is therefore closed:

```text
from             -> resolved
evidence-from    -> execution_failed | contract_failed
```

This is a semantic boundary, not merely a convenience rule. A successful producer's downstream dataflow must go through its `ActivationResolution`. `evidence-from` is therefore invalid on `resolved` even when that particular resolution happened to follow a physical Waking. Exact substitution makes the distinction load-bearing: a producer may be `resolved` with no Waking at all, and graph satisfiability must not change according to whether reuse or physical execution happened to satisfy the Activation.

Likewise, `input_conflicted` has neither an `ActivationResolution` nor a triggering Waking, so it can supply neither source class from the conflicted Activation itself. `skipped` supplies neither. `abandoned` is not a V1 evidence-producing failure disposition; failure recovery that requires retained Waking evidence routes from `execution_failed` or `contract_failed`.

A slot declaration tells the engine what candidate value may be observed and harvested into retained evidence, subject to persistence policy, even when the result contract as a whole failed. A representative case: an implementation Summon exposes its whole workspace as a tree slot; on `resolved` a review Summon consumes it with ordinary `from`, while on `contract_failed` a diagnosis Summon consumes the same slot with `evidence-from`. Whole-view access is slot granularity, not a separate mechanism.

Evidence availability after a statically valid failure route remains factual. A failed Waking may not have produced a valid candidate for the requested slot, or retention policy may not have preserved it. That runtime absence is distinct from a statically impossible source class: validation establishes that the route *can* have the required kind of source, not that every failed process will have produced every candidate value.

To the consumer and to the reuse envelope both source classes are identical once resolved — an immutable value bound at a target path. In durable input-resolution evidence they remain explicitly distinct, preserving the law that retained evidence becomes visible to a fresh execution only through an explicit failure-recovery binding and never as ambient context. The triggering-Waking rule makes evidence references deterministic: no evidence input ever selects among historical attempts by recency or search.

Static routing validation is therefore a **possibility-safety** rule over the producer's effective policy. Every input-derived Summon edge must be activatable by at least one disposition, and **every** disposition that can activate that producer→consumer edge must be capable of supplying every value binding carried on it. A `from` edge routed on both `resolved` and `contract_failed` is invalid; an `evidence-from` edge routed on both `contract_failed` and `resolved` is likewise invalid. Guaranteed-unsatisfiable combinations are definition errors rather than runtime scheduler states.

`project.capture` and Gather outputs are separate source mechanisms rather than Summon terminal-disposition outputs: `project.capture` is instance-initial immutable state, while a Gather slot becomes available when its authoritative projection is recorded. Ordinary `from` bindings from those sources do not use the Summon disposition matrix above.

### Entry declaration and selection — settled for V1

A Ritual **declares its activation roots explicitly**; entry is never inferred from in-degree. A Summon with no derived incoming edges that is neither a declared entry nor an expansion template is a validation error rather than a silent additional root, and every Summon must be reachable from a declared entry or be an expansion template. An entry Summon has no derived incoming edges.

Which declared entries activate is an **invocation-time selection**, supplied when the graph instance is created or later queued:

- a Ritual with exactly one declared entry needs no selection — the sole entry is selected automatically;
- with two or more declared entries, selection is mandatory, and an invocation without one fails with a diagnostic enumerating the configured entry points;
- several entries may be selected together; each selected entry activates as an ordinary root.

The selected entry set is part of the **effective instance configuration**, recorded in the configuration snapshot and explainable by `--why` — never a mutation of the definition. The precondition that motivated a selection is external reality: GIWRI records which entries were selected, not why, per semantic opacity.

Reserved, not V1: alternative entries whose branches reconverge on a shared downstream consumer. V1 fan-in is an AND-join, so a consumer fed by an unselected branch is `skipped` through ordinary propagation; alternative-entry convergence belongs to the later OR-join/conditional-control work.

Mapped-expansion population handling is **not** another fan-in join mode. Ordinary fan-in above remains the fixed V1 AND-join over incoming graph edges. Expansion success/failure tolerance, candidate selection, and other population-level decisions are expressed after Gather as ordinary computation; they do not add a `join_mode` to fan-in or Gather.

---

## Successful values, failure evidence, and authoritative records are distinct

A successful Activation and a failed Waking must not collapse into one undifferentiated artifact namespace.

Successful declared values enter normal durable lineage through the recorded `ActivationResolution` and associated result records.

Failed Wakings may retain configurable evidence separately. Different failures have different research/debugging value.

An `input_conflicted` Activation retains conflict evidence about its incoming immutable facts, not Waking evidence: no Waking occurred.

Scratch remains disposable execution state and never becomes retained artifact/failure-evidence bytes.

> **Preservation makes values durable; recording makes terminal facts authoritative. Neither means successful execution.**

A failed Waking may therefore preserve valuable evidence and record its terminal facts without becoming a successful Activation resolution; a pre-Waking input conflict may likewise record valuable conflict evidence without creating a Waking at all.

---

## Minimal Waking lifecycle and crash-consistency boundaries

GIWRI should persist the smallest set of lifecycle facts needed to make recovery unambiguous. Internal execution phases are implementation details unless crossing them changes what recovery is allowed to assume.

The central ordering law is:

> **Record authority before action; preserve content before recording references.**

Input resolution and reuse planning happen before a Waking is authorized to execute. Sandbox preparation, immutable-input retrieval, and materialization of a successfully resolved input set also happen before Waking authorization. Failure in those pre-launch engine/staging steps is not a half-created Waking. A semantic input contradiction is different again: it terminalizes the Activation as `input_conflicted` and never attempts staging. A physical Waking becomes authoritative only at the point GIWRI is prepared to permit user code to run.

### Waking existence is the launch-authorization boundary

GIWRI does not require a separate durable `LaunchAuthorized` event. Recording the Waking record itself is the authorization boundary.

The recorded Waking carries or references the facts needed to identify the physical attempt, including its Activation, ExecutionContinuation, resolved/effective execution envelope, retry/revenance coordinates where applicable, executor evidence, and realized Waking-level fault decision where one exists.

The required ordering is:

```text
resolve Activation inputs
        |
        +-- input conflict -> record input_conflicted terminal fact, stop before Waking
        |
        +-- coherent ResolvedInputSet
                    |
             select the pinned Runtime definition
                    |
             obtain a successful RuntimeResolutionResult
                    |     (a provider refusal stops here: no Waking exists)
                    |
             compute the exact-reuse key and plan reuse
                    |
                    +-- hit -> ActivationResolution by substitution, no Waking
                    |
             reuse miss / physical execution required
                    |
             prepare and materialize private execution view
                    |
             record Waking, referencing that result
                    |
                    v
             resolve payload secrets under Waking authority
                    |
             construct the effective process environment
                    |
             user process may be spawned
                    |
             observe, harvest, record terminal facts
```

> **No user process may be spawned before its Waking is durably authoritative.**

Milestone 2.1 inserted two steps into that order, one on each side of the
authorization boundary, and both belong to it rather than sitting beside it.

Obtaining executable userspace is externally observable work, so it gets its own
durable authority before it happens and its own durable result afterwards
(`RuntimeResolution` / `RuntimeResolutionResult`, frozen in
[`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md)).
A Waking then records exactly the successful result whose realization it used,
and cannot be recorded without one. A provider refusal therefore stops *before*
any Waking exists, exactly as a staging failure does — but unlike a staging
failure it leaves durable evidence that the provider work was attempted, because
it was.

Resolving a payload secret may itself be observed or audited by the secret
provider, so it happens *after* the Waking is authoritative and before the
payload starts. That creates a second way for the engine to know no payload ran,
which is the subject of the next section.

### Known non-launch, and why it is not a spawn failure

Two steps between a durable Waking and a running payload can fail while the
engine is watching: the sandbox can refuse to realize the specification, and a
required payload secret can fail to resolve or to be delivered. In both cases the
engine *observed* that no process started, so both are **known** outcomes with an
ordinary `WakingResult` — not the ambiguous state of a Waking with no result.

The execution-level outcome is therefore `never_launched`, carrying which of the
two it was; the sandbox's own refusal taxonomy is nested within it rather than
becoming the general vocabulary. They reach two distinct registered detail codes, `spawn_failed` and `secret_unresolved`. `spawn_failed` is the existing frozen detail for sandbox/specification/spawn-side known non-launch; `secret_unresolved` remains distinct so a secret-provider failure is not falsely described as a sandbox or spawn failure.

Both follow ordinary retry policy. `ambiguous_retry` governs a Waking with **no**
authoritative `WakingResult`, and is not consulted for either of these.

### Launch-phase taxonomy

The execution boundary has four semantically distinct states. They are not interchangeable failure spellings.

| State | Durable Waking? | `WakingResult`? | What GIWRI may conclude |
| --- | --- | --- | --- |
| **pre-Waking refusal / staging** | no | no | no payload attempt was authorized; other operation records such as `RuntimeResolutionResult` or an input-conflict fact may still exist |
| **authorized, known never launched** | yes | yes, `never_launched` | this Waking's payload definitely did not start |
| **authorized, outcome missing** | yes | no | the payload is **potentially executed**; absence of a start/exit observation proves nothing stronger |
| **authorized, terminal result recorded** | yes | yes | the physical attempt has a known terminal fact; Activation resolution/terminality is still a separate semantic question |

Pre-Waking work includes input resolution, reuse planning, Runtime realization, immutable-input retrieval/materialization, resolution of `EffectiveResourceCeilings`, and every capability/host check that can truthfully be completed before Waking authority. A refusal here does not mint a Waking merely to remember that no attempt was authorized.

After Waking authority, realization steps that must occur under that authority may still fail before payload launch. Secret delivery is the existing example. Sandbox/resource setup that cannot truthfully be completed until the concrete authorized Waking is being realized follows the same **known never launched** rule when GIWRI observes the failure.

Where support or machine admissibility can be decided before Waking authorization, it should be. A Waking is not a queue token or a machine-capacity reservation. The later Servitor scheduling / execution-machine admission design may introduce its own ephemeral or durable reservation mechanism if remote execution requires one, but it must not overload Waking identity to do so.

The unavoidable crash window between durable Waking record and operating-system process creation is handled conservatively. Therefore:

> **A recorded Waking without a `WakingResult` is potentially executed.**

Recovery must never infer from absence of a later process-start/exit observation that the process definitely did not run. A sandbox-only incomplete Waking may be abandoned/fenced and followed by another Waking of the still-unresolved Activation according to ordinary retry/recovery policy. An incomplete Waking whose Summon had external-effect authority may have changed external mutable reality and therefore follows the effective `ambiguous_retry` policy frozen in [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md); it must never be replayed by assuming the prior process did not execute.

### `WakingResult` is the terminal attempt fact

V1 does not require separate durable records for process-start, process-exit, contract-validation-start/end, harvest-start/end, or similar internal phases merely to reconstruct ordinary Waking lifecycle.

A recorded `WakingResult` is the authoritative terminal attempt fact and contains or references the terminal information GIWRI wants to preserve anyway, including as applicable:

- process/spawn/timeout/signal/resource outcome;
- execution-failure or declared-result classification;
- contract-validation result;
- retained terminal timing/duration evidence;
- retained failure evidence;
- harvested immutable output references.

Normal node failures such as spawn failure, non-zero exit, timeout, kill, resource failure, or contract failure record a `WakingResult` whenever GIWRI remains capable of recording authoritative history. GIWRI-engine failure that prevents such a record is a crash-consistency/correctness problem for GIWRI's own test suite, not a new workflow outcome class. Input conflict is not a `WakingResult` class because it is discovered before a Waking exists.

### Referenced content becomes durable before result authority

Novel immutable objects may be inserted into physical CAS before they become authoritative workflow results. Before a `WakingResult`, `ActivationResolution`, input-conflict fact, Capture, Gather population, or other authoritative record references immutable content, all referenced content required by that record must satisfy the local durability contract.

A crash during object insertion may therefore leave unreachable immutable objects. Their presence does not imply a recorded semantic result and they may later be reclaimed by administrative lifecycle policy.

> **CAS presence is never a substitute for authoritative result record.**

### Activation semantic terminality is a separate fact

A `WakingResult` answers what happened to one physical attempt. The Activation remains unresolved after a retryable Waking result. When an attempt, control decision, or input-resolution decision makes the Activation semantically terminal, the corresponding semantic fact is recorded:

- successful/declared-valid resolution -> `ActivationResolution`;
- contradictory immutable input projections -> `input_conflicted` terminal disposition plus durable conflict evidence, with no Waking;
- terminal without a semantic value after/without execution -> the ordinary terminal disposition such as execution failure, contract failure, abandonment, or skip.

Where a terminal `WakingResult` directly determines the Activation's final semantic fate, the authority-store implementation should record the `WakingResult` and the corresponding `ActivationResolution` or terminal disposition atomically in one local transaction. A retryable failure records its `WakingResult` while leaving the Activation unresolved. An input conflict instead records its conflict evidence and `input_conflicted` terminal disposition atomically, without a `WakingResult`.

Thus ordinary recovery can infer lifecycle from records GIWRI needs anyway:

```text
Activation exists, no Waking, no terminal disposition
    -> no physical attempt is authorized yet

Activation input-conflict fact + input_conflicted terminal disposition
    -> immutable inputs contradicted before execution; no Waking is expected

Waking exists, no WakingResult
    -> attempt may have executed; outcome is incomplete/ambiguous

WakingResult exists, Activation unresolved
    -> terminal attempt observed; another Waking may still be allowed

ActivationResolution exists
    -> Activation resolved for downstream semantic dataflow

terminal disposition exists without ActivationResolution
    -> Activation is terminal without a semantic result value
```

No separate append-only transition log is required to represent queued/running/retrying lifecycle.

### Crash recovery is local; divergent continuation is reconciliation

These crash-ordering guarantees are local to one authority store/continuation. GIWRI does not use distributed locks to prevent independent replicas from resuming the same previously recorded frontier.

Concurrent independent resumes create sibling `ExecutionContinuation`s and may legitimately produce divergent Waking/result histories. Those histories are preserved and later reconciled or selected explicitly; the persistence layer does not retroactively declare one sibling unauthorized merely because the histories meet later.

> **GIWRI coordinates within a continuation and reconciles between continuations.**

Crash-injection conformance should kill GIWRI around at least input-conflict record, Waking record, process spawn/execution, output/CAS insertion, terminal result record, Activation terminal record, and downstream eligibility, and demonstrate that no authoritative success is inferred from stray bytes or missing records, no process is deliberately spawned without a durable Waking, and no downstream Activation consumes a half-published result.

---

## Capture, Materialize, and Publish sit at explicit filesystem boundaries

The mutable project root is not ordinary graph state.

- **Capture** observes mutable filesystem state, preserves its immutable content, and records the Capture observation/history.
- **Materialize** reconstructs immutable state into a private Waking execution view.
- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect.

Preserving output values or recording result facts never implies Publish.

Capture may be standalone with no GraphInstance. Publish may likewise select arbitrary retained historical trees/evidence, not only a final successful node.

Merge Publish captures the current destination, computes and preserves the merged value, records the merge result, and only then mutates the external root. Force Publish bypasses reconciliation but not preservation: displaced managed state must become recoverable immutable content before GIWRI makes it unreachable from the mutable filesystem.

Normative details live in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).

---

## Partial resume reconstructs from recorded facts

Resume must not depend on retaining one live scheduler continuation.

Recorded Activation/Waking history, resolved input sets or input-conflict facts, collection/expansion membership, and Activation resolutions are durable.

Restarting reconstructs unresolved work from the exact recorded frontier under the pinned GraphInstance definition/configuration.

A recorded Waking without a `WakingResult` is an incomplete physical attempt that may have executed; it must not masquerade as completed work or be treated as definitely never-started. An `input_conflicted` Activation, by contrast, is already terminal and must not be converted into an incomplete or retryable Waking state on resume.

Once a runtime collection and expansion membership are recorded, ordinary resume uses those exact recorded facts rather than rerunning a stochastic producer to discover a potentially different membership.

Definition change during unfinished work requires explicit migration/fork into a new GraphInstance rather than silent reinterpretation.

---

## Fan-out cardinality is not concurrency

GIWRI should not impose a small arbitrary semantic ceiling on fan-out merely because a graph contains many activations.

Large graph cardinality is distinct from execution concurrency. Servitor scheduling determines which eligible work is proposed for execution; hard simultaneous-execution admission is a machine/host policy enforced where the payload will run. The detailed scheduler/admission design is deferred and is not workflow semantics.

Expansion membership itself must be durable before mapped children become eligible, so interruption/resume does not change which children exist.

---

## Mapped expansion identity, reuse, nesting, and gather

Mapped expansion should introduce as little new execution behavior as possible. Its special engine responsibility is to establish **which members exist**; ordinary Activation, Waking, retry, revenance, reuse, immutable dataflow, and explicit reconciliation semantics govern what happens to those members afterward.

> **Expansion determines who exists. Activation semantics determine what each member does. Reuse determines who needs a Waking.**

### Expansion visits and mapped occurrence identity

An authored expansion site is distinct from a runtime `ExpansionInstance`. Every causal visit to a declared expansion site creates a new expansion instance, including a revenant visit through bounded recurrence, even when the new visit consumes the exact same immutable collection value as an earlier visit.

Each authoritative member of an expansion receives a durable mapped **occurrence identity scoped to that expansion instance**. Occurrence identity is distinct from content equality, semantic key, and ordinal position.

The model therefore distinguishes at least:

- authored expansion-site identity;
- runtime expansion-instance identity;
- recorded immutable collection value/result identity;
- mapped occurrence identity for this member of this expansion visit;
- mapped content/value identity;
- optional mapped key;
- ordering/ordinal metadata;
- child Activation identity;
- Waking identities where physical execution occurs.

Duplicate mapped **values** are valid and remain distinct occurrences.

A workflow may optionally declare a mapped key for semantic addressing/correspondence. When keying is declared, the key must be unique within the recorded membership of that expansion instance. Duplicate mapped keys are an invalid address space and cause expansion/contract failure before any mapped child becomes eligible. A non-unique classification or label remains ordinary mapped-item data rather than a GIWRI mapped key.

Ordinal position may be retained as ordering/display metadata and may be deliberately exposed as a mapped semantic input. It is not the sole durable member identity. Likewise, a mapped key, ordinal, occurrence ID, or other metadata affects exact-reuse compatibility only when the workflow actually exposes it as part of the mapped child's semantic execution envelope.

### Mapped children use ordinary Activation and reuse semantics

Every mapped occurrence creates a current mapped Activation of the already-declared Summon/template. A retry is another Waking of that same mapped Activation. A later recurrence through the expansion site creates a new expansion instance with new occurrences and new child Activations.

Each current mapped Activation resolves its immutable inputs and then independently undergoes the ordinary Summon reuse/substitution policy. An input-conflicted mapped Activation terminalizes before reuse or Waking exactly like any other Activation. This means a revenant or repeated fan-out may reuse only a compatible subset of prior child results while physically waking the rest.

For example, a later expansion may resolve five current mapped Activations where three are exactly substitutable and two require Wakings. GIWRI does not need a separate "partial fan-out cache" mechanism; partial fan-out reuse is ordinary per-Activation substitution applied to the current expansion membership.

Reusing the immutable collection-producing result does not reuse the current expansion visit or its child Activation identities. The current `ExpansionInstance` and current Activations remain part of current-run provenance even when every child is exactly substituted.

### Nested fan-out composes recursively

V1 permits nested declared expansion when it falls out of the same machinery. A mapped Activation may causally reach another expansion site already declared in the pinned definition; that site creates an ordinary child `ExpansionInstance`, whose occurrences create ordinary mapped Activations.

Nested mapping does not introduce a nested-specific scheduler, cache, retry model, gather model, or durable compound identity. Causal ancestry is authoritative; a human-readable nested path may be derived for display or `--why` without becoming the identity model.

If a proposed nested-map feature requires special runtime machinery beyond ordinary declared expansion composition and Ritual grammar/validation, that additional mechanism is not implied by V1 nested mapping and requires separate design.

### Gather is a projection declaration over an authoritative terminal population

Expansion membership becomes authoritative before any mapped child is eligible. Gather therefore observes the exact recorded population, not whichever outputs happen to exist.

For V1, the primitive Gather barrier closes when every authoritative member has reached a terminal disposition. A member may be terminal with an `ActivationResolution`, or terminal without one because execution/contract failure, input conflict, abandonment, skip/control disposition, or another explicitly modeled terminal class prevented a semantic result.

> **Terminality is an observation. Acceptability is ordinary workflow computation.**

A zero-cardinality expansion is a valid recorded empty population. It is not globally equivalent to `SKIPPED`.

The engine must preserve a raw factual population representation sufficient to reconstruct the expansion without hidden scheduler state. Conceptually it includes, for every authoritative occurrence:

- occurrence identity;
- mapped key when declared;
- order/ordinal metadata where applicable;
- mapped semantic value/binding information;
- child Activation identity;
- terminal disposition;
- `ActivationResolution` and exposed immutable output references when one exists;
- structured execution/contract/input-conflict/abandonment information when no resolution exists;
- references to retained terminal evidence where retention policy preserved it.

At population level it preserves the expansion instance, exact authoritative membership/cardinality, completeness/terminality, and counts or equivalent derivable facts by disposition.

A **Gather declaration is a projection over those authoritative population facts**. It declares which member facts and which declared member outputs become ordinary immutable Gather slot values, and how those observations are canonically organized. Gather options therefore answer questions such as:

- which member output slots matter to this downstream computation;
- whether terminal disposition or aggregate disposition counts are exposed;
- whether mapped key/ordinal information is part of the semantic population;
- whether selected retained failure evidence is deliberately projected;
- how absence of a requested output from a terminal failed member is represented.

> **Gather options describe observation, not judgment.**

A narrow projection might expose only successful result values plus `resolved/total` counts. A failure evaluator might instead project each member's disposition together with selected retained workspace/evidence slots. An experimental workflow may deliberately expose still richer identities or attempt facts when those observations are part of the experiment. Facts not projected remain provenance/history rather than hidden semantic context.

The complete provenance manifest and the ordinary semantic population exposed by Gather are therefore distinct concerns. Incidental current-run observation identities need not perturb downstream exact-reuse compatibility unless the workflow explicitly projects them as semantic inputs. Full provenance remains inspectable and may be deliberately bound or projected when a workflow needs it.

Gather itself does **not** decide whether the population is acceptable, choose winners, reconcile divergent outputs, classify failures, request retries, or branch control flow. Those are ordinary computations over Gather outputs.

### Population interpretation and branching are ordinary Summon computation

A downstream Summon consumes Gather slots through ordinary `input` bindings and may implement arbitrary deterministic or agentic population logic: acceptance thresholds, top-k selection, scoring, reconciliation, failure classification, retry-set construction, or any other workflow-specific decision.

For example, an authored Summon may express: select the top five candidates if at least 80% of the Expansion members resolved successfully; otherwise produce a different declared outcome and route another evaluation pass. Nothing about that rule belongs in Gather.

GIWRI may ship **predefined reusable Summons or authoring sugar that expands to ordinary Summons** for common population decisions. Representative conveniences include:

- require all members to have resolved, appropriate for all-required work such as parallel compilation;
- require at least one member to have resolved, appropriate for lossy best-of workflows;
- expose/use successful results while separately routing a failure path when any members failed, appropriate for code-review-style workflows where completed reviews remain useful evidence;
- require a declared resolved fraction or count before advancing.

These conveniences are examples and composition sugar, not privileged Gather modes. They consume the same projected Gather values an author-written Summon can consume and branch through the same ordinary Summon result/output-policy machinery.

> **Any supplied population helper must be reproducible by an ordinary Summon from Gather-exposed semantic values.**

This keeps the decision space open-ended without growing the engine. New acceptance, selection, reconciliation, or branching rules are authored computation rather than requests for new engine-level join semantics.

If successful per-member results need to drive work **before** the full Expansion population is terminal, that early work proceeds on ordinary per-member causal paths. Gather remains the full-population terminal barrier; it does not become a streaming or partial-population control mechanism.

### Gather does not implicitly reconcile divergent state

Gather projects member facts and values; it does not decide how divergent immutable states become one downstream state.

If mapped members each produce divergent workspace/project trees, selecting one candidate, deterministic common-base merging, n-way reconciliation, concatenation, agent synthesis, score-based choice, or another combination is an explicit downstream Summon computation. Existing immutable-state law continues to apply:

> **Combining divergent state is computation. It is never implicit storage behavior.**

Selecting one candidate tree inside a Ritual is workflow-local dataflow selection and is not automatically a project-state Promotion. Promotion remains a separate authority boundary.

This separation keeps Gather semantically generic:

> **Expansion defines who exists. Gather declares which facts about that population become data. Summons decide what those facts mean.**

---

## Vigils are dedicated control nodes

The initial human-in-the-loop model is a dedicated **Manual Gate** node whose suspended state is a **Vigil**.

A Vigil:

- does not run an arbitrary shell command while waiting;
- does not require a Servitor/process to remain alive;
- durably records that graph progress requires structured human judgment;
- may present prior artifacts/evidence;
- resolves by selecting/supplying one of its declared outcomes;
- is separate from notification delivery.

A request for more authority, budget, clarification, review, or any other domain-specific judgment is **not** a special engine event. An ordinary Summon may emit a typed result value whose declared output policy routes to a Vigil. The Vigil consumes that request/evidence and selects one of the Ritual's declared continuations. It does not rewrite the requesting Waking, widen an already-authorized execution envelope, or invent a continuation that was not declared in the pinned graph.

This is the generic composition:

```text
ordinary Summon
    -> typed result / declared branch
    -> Vigil
    -> declared human-selected outcome
    -> ordinary declared continuation
```

The engine remains semantically opaque to whether the workflow author calls that pattern escalation, approval, budget review, candidate selection, or something else.

The Bell Tower may notify a person that a Vigil requires attention, but notification failure must not change authoritative gate state.

---

## Fault campaigns are execution overlays

Fault injection experiments on a Ritual without rewriting its ordinary functional definition.

Fault/intervention provenance is ordinary authoritative execution evidence when an intervention occurs.

The first fault-engine version targets **physical Wakings only**.

Important requirements remain:

- injected failures are distinguishable from organic failures;
- campaign identity and fault family are preserved;
- reuse planning occurs before Waking-scoped fault assignment;
- exact-substituted Activations have no Waking and therefore no Waking-level fault decision;
- input-conflicted Activations have no Waking and therefore no Waking-level fault decision;
- retry always creates another Waking and retry-coordinate fault decision;
- revenance creates a new Activation and receives a new revenance-coordinate fault decision only if it physically executes;
- destructive fault authority remains separate from normal workflow, reclamation, Publish, and engine-private authority.

> **A Waking-scoped intervention must not determine whether its target Waking exists.**

### Effective Waking fault locus

The deterministic fault locus is the complete effective execution envelope presented to the sandbox before perturbation.

> **If a declared or bound value changes what the Waking can observe, execute, access, produce, or is permitted to do, it participates in the fault locus.**

This includes exact resolved semantic inputs, filesystem bindings/paths/access, mapped bindings, outputs/result contracts, capabilities, network/effect permissions, relevant runtime/resources, the pinned Runtime definition, the realization the Waking actually executed against, and other declared values that change the sandbox contract.

Historical identities and descriptive metadata such as GraphInstance/Continuation/Activation/Waking IDs, scheduler order, wall time, titles/tags, and unrelated topology do not perturb fault assignment merely because they identify the observation. A changed Runtime realization is the opposite case and is not metadata: it changed what the payload executed against, so it may legitimately change the locus. See [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md) §4.1.

Retry and revenance coordinates do participate as semantic repeated-execution coordinates.

### Addressable deterministic randomness

Fault randomness is addressable rather than consumed from a mutable global stream.

A conceptual address includes:

```text
root seed
+ random-derivation algorithm version
+ fault-policy revision
+ fault-family domain
+ effective Waking execution-envelope digest
+ revenance coordinate
+ retry coordinate
```

Changing concurrency, scheduler interleaving, GraphInstance identity, or unrelated graph structure must not shift decisions at an otherwise unchanged semantic locus.

The realized intervention itself is retained as historical truth.

See [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md).

---

## What remains intentionally open

These commitments do **not** freeze:

- Ritual TOML/table syntax;
- exact structured-result schema;
- exact retention-policy vocabulary;
- exact persisted record names/encodings for resolved input sets and input-resolution conflicts;
- exact API/syntax for prior-evidence bindings;
- exact Capture/Publish CLI syntax;
- exact project merge implementation;
- exact fan-out/gather shorthand syntax;
- exact persisted record/type names and canonical encodings for mapped population facts;
- simulator implementation;
- concrete fault-family taxonomy or keyed-random primitive;
- physical storage/database layout;
- replication transport protocol;
- later richer interactive-agent adapters.

The important boundary is that future syntax and implementation encode these semantics rather than accidentally redefine them.
