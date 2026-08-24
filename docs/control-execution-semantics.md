# Control and execution semantic commitments

This document records semantic decisions that should survive independent of eventual Ritual authoring syntax. It is intentionally **pre-format**: field names and TOML representation remain open, but these behaviors should not be re-decided accidentally as surface-syntax questions.

These commitments complement [`technical-spec.md`](technical-spec.md), [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md), [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md), [`workflow-definition-lineage.md`](workflow-definition-lineage.md), [`decentralized-project-state.md`](decentralized-project-state.md), and [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md).

## Boring execution kernel, rich immutable evidence

GIWRI's execution kernel should remain deliberately boring and independent of higher-level analysis.

The kernel executes a pinned graph definition, resolves activations, assigns physical Wakings, enforces declared execution/control semantics, manages private state, commits terminal results, and records authoritative execution facts. It should not calculate path entropy, decide whether a retry budget is statistically justified, compare graph architectures, fit a simulator, or optimize a Ritual from historical evidence.

> **The kernel records facts. Higher layers interpret them.**

Where practical, a graph instance and its activation/attempt history should retain or reference enough immutable information to reconstruct:

- exact definition revision and elaborated graph;
- normalized effective execution configuration;
- declared inputs, bindings, resources, capabilities, effects, reuse/retry policy, and result contract;
- exact resolved semantic input values for each Activation;
- Activation, Waking, retry, revenance, and continuation identities;
- ready, queue, start, end, commit, retry, reuse, block, and abandonment facts;
- structured outcome/failure class;
- committed artifacts and retained failure evidence;
- resource/runtime/tool/environment identities where useful and safe;
- fault campaign/intervention evidence;
- control-edge traversal and reason.

> **Preserve observations; recompute interpretations.**

Detailed provenance must not become indiscriminate environment capture. Secrets and credentials remain outside retained plaintext snapshots.

---

## Static declaration, dynamic traversal and declared multiplicity

The pinned definition declares executable templates, expansion sites, and permitted connectivity.

Runtime may traverse declared control and may instantiate finite mapped activations at declared expansion sites from committed finite collections. Runtime may not introduce undeclared executable definitions or connectivity relations.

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

---

## Activation dataflow is immutable value routing

The CAS may contain many concurrent branch states. No Activation discovers ordinary graph inputs by searching for “latest,” by producer name, by pathname, or by object insertion order.

> **Data flows through the graph by immutable value reference.**

Before reuse planning or execution, each Activation receives an immutable resolved input set selected through its realized causal predecessors and declared sources.

The same logical/process path may therefore differ between Activations:

```text
Activation A17: /app -> TreeDigest R7
Activation A18: /app -> TreeDigest R12
```

`read` means immutable within one resolved execution view. It does not mean globally constant across graph execution.

A retry preserves the exact resolved input set of its Activation. New state committed by other branches while the retry is pending does not flow into that retry.

A revenant Activation resolves inputs anew from its new causal position.

This ordering is frozen:

```text
causal predecessors resolve
        |
construct immutable resolved input set
        |
construct effective Activation envelope
        |
reuse/substitution decision
        |
        +-- substitute -> ActivationResolution, no Waking
        |
        +-- execute -> Waking(s) -> ActivationResolution
```

A cache/reuse decision never chooses which inputs an Activation receives.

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

---

## Execution identities are portable across replicas

Durable graph-instance, continuation, Activation, Waking, and related observation identities must survive copying and merging project state between machines.

Machine-local database row numbers, insertion order, process IDs, scheduler sequence numbers, and similar implementation details may be useful metadata but must not be the sole identity of mergeable history.

Copied observations preserve identity; independently executed work receives distinct observation identity even when content/fingerprints happen to match.

Every GraphInstance has explicit `ExecutionContinuation` ancestry. Concurrent resumes from one committed frontier create distinct sibling continuations rather than being silently collapsed.

---

## Reuse, substitution, deduplication, and prior evidence are separate

GIWRI must support deterministic and nondeterministic work without forcing both into one purity model.

Three questions are distinct:

1. are two immutable values physically/content-identical and therefore deduplicable?
2. may a prior compatible committed result substitute for current physical execution?
3. may prior results/evidence be exposed as semantic context to a fresh execution?

### Exact substitution

A prior compatible committed result may resolve a new Activation without a Waking.

Compatibility is evaluated against the current Activation's resolved semantic values and effective execution contract, not merely against historical node identity or CAS presence.

A substituted Activation still receives a current-run `ActivationResolution` whose provenance records the historical substitution source. Downstream causality therefore remains through the current graph.

Exact substitution applies to a new Activation, including revenance. It does not apply to retry.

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

---

## Execution failure, contract failure, and declared outcomes

Process exit status is not sufficient to define workflow success/failure.

GIWRI distinguishes at least:

1. **Execution failure** — spawn failure, timeout, kill, resource exhaustion, infrastructure error, etc.
2. **Contract failure** — process ran but declared outputs/result contract were not satisfied.
3. **Declared semantic outcome** — process produced a valid result whose meaning may be positive or negative.

A valid negative result is not necessarily failed execution.

Policy may map outcome classes to retry eligibility, control edges, evidence retention, terminal graph state, and attention/human review.

GIWRI remains semantically opaque to domain meanings such as candidate, evaluator, or score.

---

## Edge activation policy and fan-in resolution — settled for V1

### One edge kind

Declared edges are **one kind**: a directed edge from a producer Summon to a consumer Summon, carrying an **optional value binding** (a producer output slot bound to a consumer target path and access mode). "Artifact-derived" and "order-only" describe whether a value binding is present, not distinct edge classes with distinct gating, hashing, or diagnostic machinery. All declared edges participate identically in cycle detection and in the canonical elaborated-graph identity, with the value binding and activation policy part of the hashed structure.

### Producer output policy activates edges

Edge activation is a **producer-side declared output policy**, not a property of the edge or a consumer-side gating rule. When an Activation reaches a terminal disposition, its Summon's declared policy maps the closed disposition vocabulary (`resolved` / `execution_failed` / `contract_failed` / `abandoned` / `skipped` detail classes as applicable) to the set of outgoing edges activated next: none (a declared halt or a dead-end leaf), one, or several (ordinary fan-out, including parallel dead-end branches such as an audit/logging spur).

The **default policy** is: activate all outgoing edges on `resolved`, activate none otherwise.

A workflow-stopping outcome is a policy that activates nothing and declares a terminal graph state; always-continue is a policy that activates its edges on every disposition class; conditional branching switches disposition classes to different edge sets. These are all the same mechanism.

**Envelope predicates are reserved, not V1.** The durable policy record shape must reserve switching on declared keys/values of a typed result envelope, with predicates that are deterministic, declared in the pinned definition, and evaluated only against committed resolution values — never against retained Waking evidence. The predicate language itself is deliberately deferred with the rest of rich conditional control; V1 policies switch on disposition classes only.

A consumer whose incoming edge is not activated receives the ordinary `skipped` disposition through its own policy, so non-activation propagates by the same mechanism rather than a separate rule.

### Fan-in is an AND-join over ordinary declared bindings

A consumer with multiple incoming edges becomes eligible when **every** incoming edge has been decided and activated (AND-join). Any incoming edge decided as not-activated makes the consumer `skipped` under the default policy.

Multiple activated incoming value bindings are assembled into the consumer's resolved input set using the same target-path and binding-scope rules as any other Activation input. Fan-in does not introduce a second state-combination algebra.

- bindings to distinct, semantically coherent target scopes coexist in one execution view;
- multiple bindings of the **same immutable value** to the same target may converge when their target/access semantics are compatible;
- incompatible overlapping target scopes, or different immutable values bound to the same target, are a typed input-resolution conflict surfaced before any Waking exists;
- an immutable tree bound at one target is one semantic value for fan-in purposes. GIWRI does **not** recursively union that tree with a different tree bound at the same target merely because their internal changed paths happen to be disjoint.

Thus the ordinary no-implicit-merge law remains literal:

> **Fan-in waits for its predecessors and routes their declared values. It does not reconcile divergent values.**

If a workflow needs to preserve both divergent trees it binds them to distinct declared targets. If it needs one reconciled tree, an explicit downstream merge/reconciliation Summon consumes the divergent values and produces a new immutable value. Renaming, priority choice, three-way merge, n-way synthesis, or other reconciliation therefore remains ordinary workflow computation rather than a privileged fan-in `join_mode`.

The durable resolved-input record already preserves the exact sources, targets, access modes, and immutable values needed to explain the assembled input set and any conflict. No separate fan-in join-mode field is required for V1.

### Evidence inputs — settled for V1

A declared input may bind **retained evidence** instead of a resolution value. The two source classes share one mechanism and differ only in what they resolve against:

- an ordinary input resolves a named slot against the producer's committed `ActivationResolution` and therefore requires a resolved producer;
- an evidence input resolves the same slot vocabulary against the **retained evidence of the triggering Waking** — the terminal physical attempt whose disposition activated the edge into this consumer — and is the ordinary input mechanism for successors activated on failure dispositions.

A slot declaration therefore also tells the engine what to harvest into retained evidence, subject to persistence policy, even when the result contract as a whole failed. A representative case: an implementation Summon exposes its whole workspace as a tree slot; on `resolved` a review Summon consumes it as an ordinary input, and on `contract_failed` a diagnosis Summon consumes the same slot as an evidence input. Whole-view access is slot granularity, not a separate mechanism.

To the consumer and to the reuse envelope both classes are identical — an immutable value bound at a target path. In the durable resolved-input record they remain explicitly distinct, preserving the law that retained evidence becomes visible to a fresh execution only through an explicit evidence/input binding and never as ambient context. The triggering-Waking rule makes evidence references deterministic: no evidence input ever selects among historical attempts by recency or search.

### Entry declaration and selection — settled for V1

A Ritual **declares its activation roots explicitly**; entry is never inferred from in-degree. A Summon with no derived incoming edges that is neither a declared entry nor an expansion template is a validation error rather than a silent additional root, and every Summon must be reachable from a declared entry or be an expansion template. An entry Summon has no derived incoming edges.

Which declared entries activate is an **invocation-time selection**, supplied when the graph instance is created or later queued:

- a Ritual with exactly one declared entry needs no selection — the sole entry is selected automatically;
- with two or more declared entries, selection is mandatory, and an invocation without one fails with a diagnostic enumerating the configured entry points;
- several entries may be selected together; each selected entry activates as an ordinary root.

The selected entry set is part of the **effective instance configuration**, recorded in the configuration snapshot and explainable by `--why` — never a mutation of the definition. The precondition that motivated a selection is external reality: GIWRI records which entries were selected, not why, per semantic opacity.

Reserved, not V1: alternative entries whose branches reconverge on a shared downstream consumer. V1 fan-in is an AND-join, so a consumer fed by an unselected branch is `skipped` through ordinary propagation; alternative-entry convergence belongs to the later OR-join/conditional-control work.

Reserved, not V1: configurable join/failure tolerance at a fan-in. The motivating taxonomy for that later work has at least three distinct shapes, none of which V1's fixed AND-join attempts to serve:

- **strict AND-join** — any activation failure among the fan-out's members invalidates the whole fan-out and its join. This is the shape for parallel computation where every member is necessary, e.g. compiling a set of translation units where one failed compile invalidates the link.
- **recorded-loss joins** — member failures are acceptable and simply recorded rather than invalidating the join, e.g. a tournament that dispatches many candidate implementations and selects the best result, tolerating a small fraction of failed Wakings as ordinary loss rather than a join failure.
- **hybrid gates** — successes are already useful and actionable as they arrive, but the gate withholds advancement until full coverage is achieved, re-running only what is still missing, e.g. code review split over disjoint subtrees, where each completed subtree's findings are actionable immediately while the gate still requires every subtree in the change set to be reviewed before advancement.

V1 ships only the fixed AND-join default described above. These three shapes motivate the later configurable join-mode work; they are not V1 surface.

The intended implementation direction for that later work is **decoupling gather from control flow** rather than growing a privileged join-mode algebra. Gather stays a pure collector: it assembles the n runtime mapped results — including per-member disposition and failure facts where the declared projection binds them — into one coherent schema. The *decision* about what that population means is then an ordinary Summon that consumes the gathered schema as ordinary input, performs its computation the normal way, and routes through the same producer-side disposition/policy machinery every node uses for output branching. No second branching mechanism is introduced at the join. The strict AND, recorded-loss, and hybrid-gate shapes above would then ship as pre-made routing Summons — composition sugar over general gather semantics and the generic control flow, not new engine semantics.

This composition also keeps the decision space open-ended without growing the engine: richer selection and branching logic — requiring x% of members to have succeeded, choosing the top-k results, or any other population-level criterion — is built by the workflows that want it out of the supplied primitives, rather than GIWRI attempting to design a vocabulary for every possible branching decision shape.

---

## Success result commit, failure evidence, and scratch are distinct

A successful Activation and a failed Waking must not collapse into one undifferentiated artifact namespace.

Successful declared values enter normal durable lineage through the committed `ActivationResolution` and associated result records.

Failed Wakings may retain configurable evidence separately. Different failures have different research/debugging value.

Scratch remains disposable execution state and never becomes retained artifact/failure-evidence bytes.

> **Commit means durable preservation, not successful execution.**

A failed Waking may commit evidence without resolving the Activation successfully.

---

## Minimal Waking lifecycle and crash-consistency boundaries

GIWRI should persist the smallest set of lifecycle facts needed to make recovery unambiguous. Internal execution phases are implementation details unless crossing them changes what recovery is allowed to assume.

The central ordering law is:

> **Write authority before action; write content before references.**

Reuse planning, sandbox preparation, immutable-input retrieval, and materialization happen before a Waking is authorized to execute. Failure in those pre-launch engine/staging steps is not a half-created Waking. A physical Waking becomes authoritative only at the point GIWRI is prepared to permit user code to run.

### Waking existence is the launch-authorization boundary

GIWRI does not require a separate durable `LaunchAuthorized` event. Committing the Waking record itself is the authorization boundary.

The committed Waking carries or references the facts needed to identify the physical attempt, including its Activation, ExecutionContinuation, resolved/effective execution envelope, retry/revenance coordinates where applicable, executor evidence, and realized Waking-level fault decision where one exists.

The required ordering is:

```text
resolve Activation inputs
        |
reuse miss / physical execution required
        |
prepare and materialize private execution view
        |
commit Waking
        |
        v
user process may be spawned
```

> **No user process may be spawned before its Waking is durably authoritative.**

The unavoidable crash window between durable Waking commit and operating-system process creation is handled conservatively. Therefore:

> **A committed Waking without a `WakingResult` is potentially executed.**

Recovery must never infer from absence of a later process-start/exit observation that the process definitely did not run. A sandbox-only incomplete Waking may be abandoned/fenced and followed by another Waking of the still-unresolved Activation according to ordinary retry/recovery policy. An incomplete Waking whose Summon had external-effect authority may have changed external mutable reality and therefore follows the effective `ambiguous_retry` policy frozen in [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md); it must never be replayed by assuming the prior process did not execute.

### `WakingResult` is the terminal attempt fact

V1 does not require separate durable records for process-start, process-exit, contract-validation-start/end, harvest-start/end, or similar internal phases merely to reconstruct ordinary Waking lifecycle.

A committed `WakingResult` is the authoritative terminal attempt fact and contains or references the terminal information GIWRI wants to preserve anyway, including as applicable:

- process/spawn/timeout/signal/resource outcome;
- execution-failure or declared-result classification;
- contract-validation result;
- retained terminal timing/duration evidence;
- retained failure evidence;
- harvested immutable output references.

Normal node failures such as spawn failure, non-zero exit, timeout, kill, resource failure, or contract failure commit a `WakingResult` whenever GIWRI remains capable of committing authoritative history. GIWRI-engine failure that prevents such a commit is a crash-consistency/correctness problem for GIWRI's own test suite, not a new workflow outcome class.

### Referenced content becomes durable before result authority

Novel immutable objects may be inserted into physical CAS before they become authoritative workflow results. Before a `WakingResult`, `ActivationResolution`, Capture, Gather population, or other authoritative record references immutable content, all referenced content required by that record must satisfy the local durability contract.

A crash during object insertion may therefore leave unreachable immutable objects. Their presence does not imply a committed semantic result and they may later be reclaimed by administrative lifecycle policy.

> **CAS presence is never a substitute for authoritative result commit.**

### Activation semantic terminality is a separate fact

A `WakingResult` answers what happened to one physical attempt. The Activation remains unresolved after a retryable Waking result. When an attempt or policy makes the Activation semantically terminal, the corresponding semantic fact is committed:

- successful/declared-valid resolution -> `ActivationResolution`;
- terminal without a semantic value -> the ordinary terminal disposition such as execution failure, contract failure, abandonment, or skip.

Where a terminal `WakingResult` directly determines the Activation's final semantic fate, the authority-store implementation should commit the `WakingResult` and the corresponding `ActivationResolution` or terminal disposition atomically in one local transaction. A retryable failure commits its `WakingResult` while leaving the Activation unresolved.

Thus ordinary recovery can infer lifecycle from records GIWRI needs anyway:

```text
Activation exists, no Waking
    -> no physical attempt is authorized yet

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

These crash-ordering guarantees are local to one authority store/continuation. GIWRI does not use distributed locks to prevent independent replicas from resuming the same previously committed frontier.

Concurrent independent resumes create sibling `ExecutionContinuation`s and may legitimately produce divergent Waking/result histories. Those histories are preserved and later reconciled or selected explicitly; the persistence layer does not retroactively declare one sibling unauthorized merely because the histories meet later.

> **GIWRI coordinates within a continuation and reconciles between continuations.**

Crash-injection conformance should kill GIWRI around at least Waking commit, process spawn/execution, output/CAS insertion, terminal result commit, Activation terminal commit, and downstream eligibility, and demonstrate that no authoritative success is inferred from stray bytes or missing records, no process is deliberately spawned without a durable Waking, and no downstream Activation consumes a half-published result.

---

## Capture, Materialize, and Publish sit at explicit filesystem boundaries

The mutable project root is not ordinary graph state.

- **Capture** observes mutable filesystem state and commits immutable content/history.
- **Materialize** reconstructs immutable state into a private Waking execution view.
- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect.

Ordinary output commit never implies Publish.

Capture may be standalone with no GraphInstance. Publish may likewise select arbitrary retained historical trees/evidence, not only a final successful node.

Merge Publish captures the current destination, computes/commits the merge result, and only then mutates the external root. Force Publish bypasses reconciliation but not preservation: displaced managed state must become recoverable immutable content before GIWRI makes it unreachable from the mutable filesystem.

Normative details live in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).

---

## Partial resume reconstructs from committed facts

Resume must not depend on retaining one live scheduler continuation.

Committed Activation/Waking history, resolved input sets, collection/expansion membership, and Activation resolutions are durable.

Restarting reconstructs unresolved work from the exact committed frontier under the pinned GraphInstance definition/configuration.

A committed Waking without a `WakingResult` is an incomplete physical attempt that may have executed; it must not masquerade as completed work or be treated as definitely never-started.

Once a runtime collection and expansion membership are committed, ordinary resume uses those exact committed facts rather than rerunning a stochastic producer to discover a potentially different membership.

Definition change during unfinished work requires explicit migration/fork into a new GraphInstance rather than silent reinterpretation.

---

## Fan-out cardinality is not concurrency

GIWRI should not impose a small arbitrary semantic ceiling on fan-out merely because a graph contains many activations.

Large graph cardinality is distinct from execution concurrency, which is controlled separately by compatible Servitors and declared resources/capabilities.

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
- committed immutable collection value/result identity;
- mapped occurrence identity for this member of this expansion visit;
- mapped content/value identity;
- optional mapped key;
- ordering/ordinal metadata;
- child Activation identity;
- Waking identities where physical execution occurs.

Duplicate mapped **values** are valid and remain distinct occurrences.

A workflow may optionally declare a mapped key for semantic addressing/correspondence. When keying is declared, the key must be unique within the committed membership of that expansion instance. Duplicate mapped keys are an invalid address space and cause expansion/contract failure before any mapped child becomes eligible. A non-unique classification or label remains ordinary mapped-item data rather than a GIWRI mapped key.

Ordinal position may be retained as ordering/display metadata and may be deliberately exposed as a mapped semantic input. It is not the sole durable member identity. Likewise, a mapped key, ordinal, occurrence ID, or other metadata affects exact-reuse compatibility only when the workflow actually exposes it as part of the mapped child's semantic execution envelope.

### Mapped children use ordinary Activation and reuse semantics

Every mapped occurrence creates a current mapped Activation of the already-declared Summon/template. A retry is another Waking of that same mapped Activation. A later recurrence through the expansion site creates a new expansion instance with new occurrences and new child Activations.

Each current mapped Activation resolves its immutable inputs and then independently undergoes the ordinary Summon reuse/substitution policy. This means a revenant or repeated fan-out may reuse only a compatible subset of prior child results while physically waking the rest.

For example, a later expansion may resolve five current mapped Activations where three are exactly substitutable and two require Wakings. GIWRI does not need a separate "partial fan-out cache" mechanism; partial fan-out reuse is ordinary per-Activation substitution applied to the current expansion membership.

Reusing the immutable collection-producing result does not reuse the current expansion visit or its child Activation identities. The current `ExpansionInstance` and current Activations remain part of current-run provenance even when every child is exactly substituted.

### Nested fan-out composes recursively

V1 permits nested declared expansion when it falls out of the same machinery. A mapped Activation may causally reach another expansion site already declared in the pinned definition; that site creates an ordinary child `ExpansionInstance`, whose occurrences create ordinary mapped Activations.

Nested mapping does not introduce a nested-specific scheduler, cache, retry model, gather model, or durable compound identity. Causal ancestry is authoritative; a human-readable nested path may be derived for display or `--why` without becoming the identity model.

If a proposed nested-map feature requires special runtime machinery beyond ordinary declared expansion composition and Ritual grammar/validation, that additional mechanism is not implied by V1 nested mapping and requires separate design.

### Gather is a population barrier over authoritative facts

Expansion membership becomes authoritative before any mapped child is eligible. Gather therefore evaluates the exact committed population, not whichever outputs happen to exist.

For V1, the primitive gather barrier closes when every authoritative member has reached a terminal disposition. A member may be terminal with an `ActivationResolution`, or terminal without one because execution/contract failure, abandonment, skip/control disposition, or another explicitly modeled terminal class prevented a semantic result.

> **Terminality is an observation. Acceptability is policy.**

A zero-cardinality expansion is a valid committed empty population. It is not globally equivalent to `SKIPPED`.

The engine must preserve a raw factual gather representation sufficient to reconstruct the population without hidden scheduler state. Conceptually it includes, for every authoritative occurrence:

- occurrence identity;
- mapped key when declared;
- order/ordinal metadata where applicable;
- mapped semantic value/binding information;
- child Activation identity;
- terminal disposition;
- `ActivationResolution` and exposed immutable output references when one exists;
- structured execution/contract/abandonment information when no resolution exists;
- references to retained terminal evidence where policy is allowed to inspect it.

At population level it preserves the expansion instance, exact authoritative membership/cardinality, completeness/terminality, and counts or equivalent derivable facts by disposition.

The complete provenance manifest and the ordinary semantic population exposed to downstream computation are distinct concerns. Incidental current-run observation identities need not perturb downstream exact-reuse compatibility unless the workflow explicitly chooses to expose those identities as semantic inputs. Full provenance remains inspectable and may be deliberately bound as evidence when a workflow needs it.

### Gather policy is reproducible convenience, not privileged meaning

GIWRI may provide useful built-in gather policy sugar such as requiring all members to resolve, requiring at least N members to resolve, exposing only resolved member values, or performing other deterministic generic acceptance/projection operations.

However:

> **Any built-in gather policy must be reproducible by an ordinary Summon from the raw engine-exposed population facts.**

Built-in policy must not depend on hidden scheduler knowledge unavailable to a normal node. The genuinely privileged primitive is the engine's ability to know the authoritative population and turn member execution state, including terminal members without successful values, into immutable ordinary input.

This permits different workflows to make different choices over the same facts:

- a large implementation tournament may proceed with enough resolved candidates while failed members simply have no candidate value and remain counted in history;
- a code-review fan-out may use partial successful reviews for repair while a later quality gate separately refuses to clear unless all required reviews resolved;
- an all-or-nothing workload may reject continuation after any member fails to resolve.

A terminal mapped member may lack a value without disappearing from the expansion. Partial failure changes the observed state of the population; it never retroactively changes membership.

### Gather does not implicitly reconcile divergent state

Gather exposes member results; it does not decide how divergent immutable states become one downstream state.

If mapped members each produce divergent workspace/project trees, selecting one candidate, deterministic common-base merging, n-way reconciliation, concatenation, agent synthesis, score-based choice, or another combination is an explicit downstream computation. Existing immutable-state law continues to apply:

> **Combining divergent state is computation. It is never implicit storage behavior.**

Selecting one candidate tree inside a Ritual is workflow-local dataflow selection and is not automatically a project-state Promotion. Promotion remains a separate authority boundary.

This separation keeps gather semantically generic: fan-out creates a population; gather makes the completed population factual and available; ordinary workflow computation preserves, combines, filters, scores, reconciles, or selects from it.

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
- retry always creates another Waking and retry-coordinate fault decision;
- revenance creates a new Activation and receives a new revenance-coordinate fault decision only if it physically executes;
- destructive fault authority remains separate from normal workflow, reclamation, Publish, and engine-private authority.

> **A Waking-scoped intervention must not determine whether its target Waking exists.**

### Effective Waking fault locus

The deterministic fault locus is the complete effective execution envelope presented to the sandbox before perturbation.

> **If a declared or bound value changes what the Waking can observe, execute, access, produce, or is permitted to do, it participates in the fault locus.**

This includes exact resolved semantic inputs, filesystem bindings/paths/access, mapped bindings, outputs/result contracts, capabilities, network/effect permissions, relevant runtime/resources, and other declared values that change the sandbox contract.

Historical identities and descriptive metadata such as GraphInstance/Activation/Waking IDs, scheduler order, wall time, titles/tags, and unrelated topology do not perturb fault assignment merely because they identify the observation.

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
- exact persisted record names for resolved input sets;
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