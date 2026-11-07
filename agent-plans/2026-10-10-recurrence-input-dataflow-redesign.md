# Plan: redesign recurrence as explicit causal input dataflow

**Date:** 2026-10-10
**Status:** Proposed design pass. Do not extend the current `0.5.1` recurrence grammar until this plan is closed. The owner decisions of 2026-11-07 (§13) resolve the §11 findings in the text, but the folded material has not been re-reviewed. Implementation is **not authorized**.
**Scope:** Reconcile bounded recurrence with GIWRI's existing exact immutable input-binding model. Preserve the landed scheduler, durability, recovery, exhaustion, and provenance work where its semantics remain independent of authored source spelling; redesign the authoring/value-binding surface before real workflow Rituals depend on it.
**Motivation:** The currently implemented `visit.*` surface makes carried values look ambient across downstream Summons. That is incompatible with multiple independent loops, convergence, unordered execution, and GIWRI's rule that every consumer input resolves to an exact immutable causal source. The iteration number and frozen iteration limit are valuable engine-produced typed inputs, but do not justify an ambient state namespace.

## 1. Problem statement

The implemented recurrence specimen uses:

```toml
carry.plan = { kind = "tree", first = "project.capture", next = "fold.plan" }
input = [{ from = "visit.plan", target = "/in/plan", access = "read" }]
```

`project.capture` is precisely one **tree** source: the immutable GraphInstance-admission capture. It is not a general `project.<name>` value namespace. The example is valid only because `plan` is represented by that entire captured tree. A transcript, cursor, model-session handle, or selected document must instead come from a declared invocation value or an ordinary resolved producer slot.

The deeper flaw is not that `project.capture` is a tree. It is that `visit.plan` is an ambient-looking source available to downstream Summons. In a graph with two loops or an iteration-spanning side branch, a consumer should never have to infer which loop visit supplied a value. Worker completion order, wall-clock time, and a "latest output" lookup must have no bearing on dataflow.

The intended invariant is unchanged:

> Every process-visible value is delivered by one declared input binding that resolves to one exact immutable value and authoritative causal origin before the Waking is authorized.

## 2. Boundaries already supported by prior research

The comparative review did support the architectural direction, but did **not** finish the loop authoring/dataflow design.

- [`docs/workflow-tooling-failure-matrix-research.md`](../docs/workflow-tooling-failure-matrix-research.md) compares Temporal, Airflow, Argo, Nextflow/Snakemake, build systems, and LangGraph from primary sources. It rejects a single mutable shared graph-state object after identifying LangGraph's parallel checkpoint-namespace conflicts, and rejects Temporal-style deterministic replay as GIWRI's generic kernel model.
- [`docs/semantic-value-and-slot-model.md`](../docs/semantic-value-and-slot-model.md) establishes that slots are named producer outputs and that a client may not discover a "latest" value rather than consume a declared causal binding.
- [`docs/typed-value-flow-design.md`](../docs/typed-value-flow-design.md) establishes the right lower-level model: `InputBinding = exact typed source -> Summon input target + delivery adapter`; invocation, producer outputs, and engine-produced values all use that same downstream contract.

The gap is specifically the mapping from one static recurrence definition to exact dynamic producer occurrences. The accepted `0.5.1` spelling filled that gap with visit-scoped ambient carry before the source algebra, multi-loop scoping, and examples had been adequately designed.

There has been no public GIWRI release. The parser is latest-only by owner decision, so an incompatible authored-surface revision is inexpensive and preferable to preserving an unclear design.

## 3. Design decisions carried into the proposed surface

### 3.1 Retain typed iteration metadata, not a general ambient visit state

Every Activation belonging to a bounded recurrence occurrence has a durable `LoopVisit` fact. The scheduler may expose two typed JSON values through ordinary explicit input bindings:

```toml
{ from = "review.iteration.number", env = "ROUND" }
{ from = "review.iteration.max_visits", env = "MAX_ROUNDS" }
```

- `<entry>.iteration.number` is the one-based ordinal of the exact named recurrence occurrence that causally scopes this Activation.
- `<entry>.iteration.max_visits` is the immutable effective budget pinned at GraphInstance admission.
- They are engine-produced `json(integer)` values, recorded with the visit fact and included in resolved-input provenance like any other source.
- Their shapes are fixed by the declaration, not inferred: `max_visits` has the shape of the `max_visits` invocation argument, which is already constrained to integers within `1..=100`. `number` is `integer { min = 1, max = M }`, where `M` is that argument's declared maximum. Today `visit.number` is hard-coded as `1..=100` (`crates/giwri-ritual/src/typed_control.rs`). Tightening it to `M` lets environment delivery and route predicates be checked against the real bound.
- They are not mutable state, do not select values from earlier work, and do not imply a `visit.<anything>` namespace.

The owner-first spelling `<entry>.iteration.<field>` reads like every other `<producer>.<slot>` reference and names which loop the value belongs to. Independent loops are a non-goal (§12), so the qualifier is redundant today. It keeps the spelling stable if a later slice admits them. A consumer still needs one causal scope for the named entry. A join reached from incompatible occurrences of that entry is refused rather than resolved to one of them.

### 3.2 Make carried state a named temporal source with explicit consumer bindings

A temporal source is neither a global state object nor a downstream output. It is an **engine-selected input slot** of the recurrence entry. It is declared on the entry and consumed only by ordinary explicit input bindings, as `<entry>.state.<name>`.

It is addressed like a slot, but it is not an output:

| Reference | Available | Origin |
| --- | --- | --- |
| `review.notes` (ordinary slot) | after the `review` Activation resolves | what `review` wrote |
| `review.state.plan` (state slot) | when the `review` Activation is admitted | the engine-selected `initial` or `previous` source fact |

A state slot's provenance always names the selected source fact (`prepare.plan`, or `fold.plan` from occurrence n−1), never the entry as author. The entry does not produce it and cannot alter it.

```text
state.<name>:
  first recurrence occurrence -> exact initial source
  later recurrence occurrence -> exact declared source from the immediately prior occurrence
consumer binding:
  delivery                    -> ordinary file/env/stdin adapter
```

The resulting value is visible only to Summons that explicitly bind its qualified source, such as `review.state.plan`. Other values use ordinary declared producer-slot bindings. The normal dynamic graph resolution maps a producer reference to the exact producer Activation in the relevant causal occurrence; it never chooses by timestamp, completion order, or a global/latest value table.

The normalized recurrence definition must retain both branches of this selector even if concise syntax later omits the common case:

- **initial source** — an invocation value, the GraphInstance capture tree, or a resolved slot of a lead-in Summon: one of the acyclic Summons that run before the loop is entered (§6.3 rule 1). A lead-in slot is an ordinary data dependency. Occurrence one is admitted only after that slot has resolved, which is the guarantee slots already provide, and the lead-in never admits a later occurrence;
- **recurrent source** — an ordinary resolved output slot from the immediately preceding loop occurrence, selected by the inferred back-edge causal path.

An entry Summon may have no temporal selector at all. A bounded retry/evaluate loop needs only control recurrence and iteration metadata.

### 3.3 Preserve explicit state-update provenance

The recurrent source must name an ordinary output slot. There is no invisible retained sandbox state between Activations:

- a transcript must be preserved as a `file`/`json` output slot;
- a model-provider conversation must be represented as a durable session-handle value output slot;
- a revision plan is a `tree` or `file` output slot;
- if a separate `fold`/merge Summon creates the next state, its slot is the recurrent source.

The common self-update case may receive surface sugar only after its exact meaning is specified: it would normalize to the immediately prior activation of the entry Summon's named output slot. It must remain a definition error when that output is missing or type-incompatible. A different producer remains explicit.

### 3.4 Do not require named consumer ports unless a concrete need proves one

The current consumer binding already has an identity: consumer Summon + exact source selector + delivery target/adapter. Introducing a second named input-port namespace merely to express recurrence is not justified yet.

The temporal-source declaration avoids making a consumer port stand in for a recurrence state name. A named input port is acceptable only if it solves a demonstrated problem—such as one logical input delivered through multiple adapters or a stable API-level input contract—without reintroducing ambiguous state names.

## 4. Remaining implementation-design questions

1. **Self-update shorthand.** Keep explicit `previous = "review.transcript"` for the first schema revision. Only add shorthand after real fixtures show it improves understanding without obscuring provenance.
2. **Initial-source vocabulary.** The closed source classes are invocation, `project.capture`, and resolved lead-in Summon slots. Gather is deferred (§6.3 rule 2). `project.capture` remains one tree; a narrower later observation requires an explicit Capture Summon slot.
3. **Ordinary dynamic slot resolution.** Specify the exact predecessor Activation/LoopVisit pairing in the AST normalization and records, including an iteration-spanning side branch.
4. **Joins.** Prove that a join consumes explicit named producer slots or explicitly qualified temporal sources; it never obtains a value from an implicit iteration scope.
5. **Identity and reuse.** Confirm that temporal-source declaration identity, selected `LoopVisit`, source fact, delivery adapter, and iteration fact enter `ResolvedInputSet` and reuse explanation without making observation timestamps semantic.

## 5. Comparative research findings

The prior survey correctly rejected a mutable global workflow-state object. This pass revisited its sources at the level of **authoring dataflow**, and adds Nextflow's now-documented preview recursion. The comparisons establish a design boundary, not a proposal to copy another system's surface grammar.

| System | Mechanism and useful finding | GIWRI decision |
| --- | --- | --- |
| [Temporal](https://docs.temporal.io/workflow-definition) | Durable progress is recovered by replaying a command/event history. Workflow-local variables are replay-local coordinator state; workflow code must emit the same command sequence for the same history. | **Reject as the generic Summon-value model.** Preserve explicit durable scheduling facts, but do not make coordinator memory or replay state an authored source. |
| [Argo](https://argo-workflows.readthedocs.io/en/latest/variables/) | Task outputs are named and referenced by producing task; loop aggregation is explicit and only exists after the loop completes. | **Adapt named output addressing.** GIWRI source spelling names a static source declaration, but resolves to an exact dynamic causal occurrence. |
| [Nextflow recursion](https://docs.seqera.io/nextflow/workflow#process-and-workflow-recursion) | `recurse` feeds a preceding output into the next invocation and requires matching inputs/outputs. Its dataflow model warns that multiple queue inputs create nondeterministic pairings. | **Adopt the recurrence shape; reject queue pairing.** A recurrent value has an explicit initial source and previous-occurrence source; arrival/completion order never selects it. |
| [Nextflow inputs](https://docs.seqera.io/nextflow/process#multiple-inputs) | Process inputs are explicit `val`, `path`, `env`, and `stdin` bindings. | **Adapt delivery separation.** GIWRI keeps one semantic source algebra with explicit filesystem, environment, or stdin delivery; it never turns asynchronous arrivals into an implicit join. |
| [Airflow](https://airflow.apache.org/docs/apache-airflow/stable/concepts/tasks.html) / [XCom](https://airflow.apache.org/docs/apache-airflow/2.10.1/core-concepts/xcoms.html) | Task-instance identity is distinct from a definition; XCom is explicitly keyed and dynamic mapping adds an index. | **Adapt occurrence identity, reject free-form pull.** GIWRI retains durable activation/visit identity but authoring cannot issue an arbitrary historical pull or rely on default results. |
| [LangGraph](https://docs.langchain.com/oss/python/langgraph/use-subgraphs) | Shared per-thread checkpoint namespaces conflict under parallel calls. | **Reject mutable shared recurrence state.** A repeated Summon receives an immutable bound value; parallel paths never write a common carry object. |
| Build systems | The prior review's build-system conclusion remains applicable: declared action inputs are exact prerequisites, and discovery/reuse must retain an explainable reason. | **Adapt exact-input identity.** A temporal source is normalized before authorization into one ordinary resolved input with its selected visit and producer occurrence recorded. |

The key negative result is that familiar alternatives hide a choice GIWRI cannot safely make: Temporal hides it in replayed coordinator variables; LangGraph in checkpointed state; Airflow permits programmatic keyed pulls; Nextflow permits asynchronous channels but documents nondeterministic multi-queue pairing. GIWRI must make the recurrence lineage and source relation visible while leaving process delivery ordinary.

## 6. Proposed authored surface: named temporal sources, explicit consumers

### 6.1 The proposal

Replace `carry.<name>` and every `visit.<name>` data source with a **named temporal source** declared on the inferred recurrence entry. It is an immutable selector definition, not a mutable object and not an implicit process input.

```toml
[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }

# `plan` is a source declaration. It delivers nothing by itself.
# It selects the narrow plan prepared from Capture on review's first occurrence
# and the exact `fold.plan` from the preceding occurrence thereafter.
state.plan = { kind = "tree", initial = "prepare.plan", previous = "fold.plan" }

input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
  { from = "review.iteration.max_visits", env = "MAX_ROUNDS" },
]
```

The abbreviated fragment assumes `prepare` is the explicit Capture-consuming prelude shown in the complete specimen below. A Ritual may name `project.capture` directly as `initial` only when the **entire project tree** is genuinely its recurrent semantic value; that should be unusual and must never masquerade as a named project field.

The `state.<name>` declaration on the entry delivers nothing by itself. A Summon, including the entry, receives the value only by naming the owner-qualified reference `<entry>.state.<name>` in one of its own `input`/`stdin`/future-argv bindings:

```toml
[ritual.summon.fold]
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
slots.plan = { path = "/out/plan", kind = "tree" }
policy.resolved = ["review"]

[ritual.summon.report]
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

The entry name is part of the source identity, so `review.state.plan` names one loop's value. A later slice that admits independent loops would give `repair.state.plan` a distinct identity without any change to the spelling. This removes the misleading `visit.*` ambient appearance and any global-current-value inference.

### 6.2 Complete authoring specimen

This is one bounded review Ritual rendered only in the proposed surface. It demonstrates that `state` does not deliver data automatically: every Summon that needs the current plan binds it at an explicit target.

```toml
giwri_schema = "0.5.2" # illustrative; no parser change has been made

[ritual]
name = "review-plan"
entries = ["prepare"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.argument.max_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 3

# Capture is deliberately confined to this explicit boundary/prelude step.
# `prepare` selects and emits the actual plan tree; it does not make the
# complete captured tree an implicit recurrence value.
[ritual.summon.prepare]
command = ["scripts/select-plan"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }
# `prepare` is a one-Summon lead-in chain; a longer chain such as
# fetch -> normalize -> prepare works the same way (§6.3 rule 1). No policy
# edge to `review` is needed: `initial = "prepare.plan"` below is an ordinary
# data dependency and derives the lead-in edge (§6.3 rule 2). `review` is not a
# Ritual entry; that lead-in edge admits its occurrence 1 only.

[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
state.plan = { kind = "tree", initial = "prepare.plan", previous = "fold.plan" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "file" }
policy.resolved = ["summarize", "check"]

# `summarize` and `check` need no policy edge to `decide`: decide's input
# bindings already derive both edges and its AND-join.
[ritual.summon.summarize]
command = ["scripts/summarize"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.summary = { path = "/out/summary.json", kind = "file" }

[ritual.summon.check]
command = ["scripts/check"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.findings = { path = "/out/findings.json", kind = "file" }

[ritual.summon.decide]
command = ["scripts/decide"]
input = [
  { from = "summarize.summary", target = "/in/summary.json", access = "read" },
  { from = "check.findings", target = "/in/findings.json", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
  { from = "review.iteration.max_visits", env = "MAX_ROUNDS" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.assessment = { path = "/out/assessment.json", kind = "json", shape = { type = "object", fields = { verdict = { type = "enum", values = ["revise", "done"] } } } }
route = [
  { when = { output = "assessment.verdict", eq = "revise" }, to = ["fold"] },
  { when = { output = "assessment.verdict", eq = "done" }, to = ["report"] },
]

[ritual.summon.fold]
command = ["scripts/fold"]
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }
policy.resolved = ["review"]

[ritual.summon.report]
command = ["scripts/report"]
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

| Consumer binding | review occurrence 1 | review occurrence 2 | Why it cannot be ambiguous |
| --- | --- | --- | --- |
| `review` ← `review.state.plan` | `prepare.plan` resolved from Capture | `fold.plan` resolved in occurrence 1 | The entry's occurrence is part of the activating obligation. |
| `fold` ← `review.state.plan` | `prepare.plan` resolved from Capture | `fold.plan` resolved in occurrence 1 | `fold` is causally scoped by the `decide` descendant of exactly one review occurrence. |
| `report` ← `review.state.plan` | `prepare.plan` resolved from Capture | `fold.plan` resolved in occurrence 1 | `report` is routed by that occurrence's `decide`, not a global latest value. |
| any consumer ← `review.iteration.number` | integer `1` | integer `2` | It is an engine value on the same durable `LoopVisit` fact, not an environment default. |

The normalized form is exact:

```text
TemporalSource(review, plan)
  occurrence 1   -> ActivationResolution(prepare, plan)
  occurrence n>1 -> ActivationResolution(fold, plan, occurrence n-1)

ResolvedInput
  consumer       -> one Activation
  declaration    -> one authored input binding
  source         -> one exact fact above
  delivery       -> binding target/env/stdin adapter
```

`previous` never means most recently completed work. It means the one statically proven producer occurrence in the immediately preceding `review` lineage. A side branch from occurrence one may still run while occurrence two starts; it cannot affect `review.state.plan` unless it is the declared `previous` producer and the causal back-edge awaits it.

### 6.3 Static rules

1. **One loop, reachable through a lead-in chain.** A Ritual has at most one statically recognized bounded recurrence component: one cycle, one loop entry, one back edge (`crates/giwri-ritual/src/recurrence.rs`). A `state.<name>` declaration belongs only on that loop entry. Two loops stay refused (§12).
   - **The loop entry need not be a Ritual entry.** A Ritual may start at ordinary entries and run a **lead-in chain**, any acyclic set of Summons outside the cycle, for example `fetch → normalize → prepare`, before reaching the loop entry.
   - This lifts two landed rules:
     - the requirement that the cycle entry be a declared Ritual entry whose "only legal incoming edge is the inferred back edge" (`typed_control.rs:74`);
     - the matching sentence in `docs/bounded-recurrence-v1-contract.md:91`.
   - A loop entry that *is* a Ritual entry keeps today's behaviour and has no lead-in edges.
   - **Legal incoming edges.** The loop entry's incoming edges are exactly its lead-in edges plus the back edge. A lead-in edge is any ordinary derived edge (from `policy`, `after`, or a data binding) whose producer is outside the cycle and not reachable from it.
   - The lead-in chain is independent of `state`: a stateless loop may have one too.
   - Other cycle members still accept no edge from outside the cycle (`MultipleEntries`).
   - **Admission by ordinal.** The loop entry's incoming edges are not an ordinary AND-join. Eligibility depends on the occurrence:
     - **Occurrence 1** is admitted when every lead-in edge into the entry has been activated for this loop scope. The back edge is ignored. With several lead-in edges (`a → review`, `b → review`), occurrence 1 waits for all of them: the same AND-join every other Summon gets.
     - **Occurrence n>1** is admitted only by the back-edge obligation from occurrence n−1. Lead-in edges never count toward a later occurrence. That includes the scheduler's fallback that accepts unscoped activations inside any visit.
   - **Visit creation.** `LoopVisit` 1 is minted only when occurrence 1 is admitted. A lead-in chain that fails, closes, or never reaches the entry creates no visit and no entry Activation; the lead-in's own terminal occurrence explains the stop.
   - **Resume.** The lead-in chain resolves at most once per loop scope (`scope_continuation`, which is stable across resume). Resume never re-runs it to admit a later occurrence.
   - **Lead-in values inside the loop.** The loop entry may bind lead-in slots directly, for example `prepare.config`, on every occurrence. Such a value is resolved once per loop scope and is the same fact on every occurrence. The edge it derives is a lead-in edge, so it admits occurrence 1 only.
   - A non-entry cycle member binding a lead-in slot derives an edge into that member, and remains refused (`MultipleEntries`); see open question §13.6.
2. `initial` names an invocation value, `project.capture`, or a resolved slot of a lead-in Summon. It is type-checked against `kind`. A direct `project.capture` initial means the whole captured tree, not a project key or an implicit selection; a narrower value comes from a Capture-consuming lead-in Summon.
   - This lifts the landed restriction that `carry.first` "cannot depend on a prior Summon" (`typed_control.rs:505`).
   - A lead-in slot named by `initial` is an ordinary data dependency. It derives one lead-in edge from that Summon to the entry, just as any binding of that slot would. Admission then follows rule 1.
   - Gather sources are **deferred** as `initial`. The V1 scheduler refuses non-Summon producers during traversal, and Gather slots carry no shape against which a json state could be proved.
3. `previous` names an output slot of a cycle member `P` that runs in every occurrence before the back edge is taken. Formally, `P` dominates the back-edge source in the cycle body, where the body is the cycle's members without the back edge, rooted at the entry. The entry always qualifies, which is the self-updating transcript case. Its selected occurrence is the preceding visit in the same lineage, and it is type-checked against `kind`.
   - **Edges.** `previous` derives an edge only when `P` is the back-edge source, which is the back edge itself, exactly as `carry.next` does today.
   - For any other `P`, it derives **no** edge. Ordering is already implied: `P` must resolve before the back-edge source can run.
   - Deriving an edge from any other `P` would add a second feedback edge into the entry, and cycle inference would refuse it as `AmbiguousBackEdge` (`recurrence.rs:143`).
   - **Shape.** For `kind = "json"`, the declaration's `shape` is the state slot's effective shape. `initial` and `previous` must each refine it, using the existing `validate_refinement` check. Every consumer, including environment delivery, is checked against that one shape. A json state without a declared `shape` cannot be delivered by `env`, and a refinement that cannot be proven is a definition error.
4. **Edge derivation for state references.** A state declaration contributes at most two edges: a lead-in edge from a lead-in `initial` (rule 2), and the back edge from a `previous` whose producer is the back-edge source (rule 3).
   - A binding of `<entry>.state.<name>` derives **no** edge, whether the consumer is the entry itself or a downstream Summon.
   - In particular, the entry binding its own state slot must not derive an `entry → entry` self-edge. Cycle inference would otherwise read that as a self-loop.
   - A downstream consumer is ordered by the edges that already put it in the occurrence's causal scope.
   - This matches how `visit.*` typed inputs derive no edge today (`graph_structural.rs` `derive_edges`).
   - Edge suppression must key on a distinct state/iteration source variant, not on `is_reserved_producer()`. That predicate covers only `project`, so `review.state.plan` would otherwise derive a `review → consumer` edge (`graph_structural.rs:789`, `:827`, `:842`).
5. `<entry>.state.<name>` may be consumed only by an Activation causally scoped by that recurrence occurrence. That is the existing `in_visit_scope` proof: the entry itself or a Summon reachable from the cycle's members.
6. `<entry>.iteration.number` and `.max_visits` are read-only `json(integer)` facts for that exact occurrence, with the shapes given in §3.1. They require the same causal-scope proof as `state`.
7. A state slot is an engine-selected input slot, not an output. It is never written by a Waking, cannot be routed from, and is not a `slots.*` declaration. Its selected source facts appear in `ResolvedInputSet`, Waking provenance, `why`, reuse explanation, and typed-reference traversal, attributed to the selected source rather than to the entry.
8. **Reference grammar.** `<producer>.state.<name>` and `<producer>.iteration.<field>` are fixed three-component references.
   - `state` and `iteration` become reserved slot names for every slot-declaring producer, Summons and Gathers alike. No `slots.state` or `slots.iteration` may be declared. These replace the reserved producer name `visit`.
   - The three-component reading applies only when the first component names a Summon. `invocation.state.x` remains field `x` of the invocation argument `state`, and `project.*` is unchanged. A `<gather>.state.*` or `<gather>.iteration.*` reference is a definition error, because a Gather cannot be a loop entry.
   - Every parser that accepts a value source, including route predicate `source` paths parsed by `ValuePath`, must apply that rule: recognize the reserved second component after a Summon name and consume the third component as part of the reference before treating any further component as a JSON field projection.
   - So `review.state.plan.title` is field `title` of the state slot `review.state.plan`, not field `plan.title` of a slot named `state`.
   - Input `from` currently accepts only two-component `SlotRef`s. It must accept these three-component references.
9. **The `state.` segment is required.** A state name may equal one of the entry's output-slot names, as in a self-updating transcript where `state.transcript` has `previous = "review.transcript"`. The two references, `review.state.transcript` and `review.transcript`, stay distinct.

An entry can have `max_visits` without `state`; bounded retry, repeat-until, and iteration-aware commands remain first-class. A recurrent transcript is a `state` source whose `previous` is the entry Summon's own compatible output slot. A separate folder/merge Summon stays explicit in `previous`.

### 6.4 Why this is preferable to the alternatives

| Surface | Benefit | Failure or cost | Decision |
| --- | --- | --- | --- |
| Repeat `from = { initial = ..., previous = ... }` on every consumer binding | No new source vocabulary. | Duplicates one semantic relation across consumers; easy for one to drift; poor diagnostics. | Reject. |
| Keep `carry.plan` and `visit.plan` | Compact for one loop. | `visit` looks ambient; it hides that carry is a selector rather than input/output; unqualified names break at convergent loops. | Replace. |
| Accumulator-owned selector: `from = { initial = ..., previous = ... }` only on the entry's own input binding; every other Summon uses ordinary output slots | No new reference form; no scope proof for downstream value consumers. | No ordinary slot names "the value this occurrence used": it is `prepare.plan` on occurrence one and the previous `fold.plan` after. `fold` and `report` must therefore consume a pass-through copy the entry re-emits as an output (`review.plan`). Their input is then whatever the entry wrote, with no engine guarantee that it equals what the entry received. | Reject. `report` in §6.2 is the deciding case. |
| Top-level `state.<entry>.<name>` | Signals "not a producer output", like `invocation.*`. | Needs `state` and `iteration` reserved as producer names; reads owner-last, unlike every other slot reference. | Reject in favour of owner-first. |
| `<entry>.state.<name>` engine-selected input slot plus explicit binding at every consumer | One recurrence relation, declared once; every delivery explicit; owner-first like every `<producer>.<slot>` reference; the engine guarantees every consumer receives the identical selected fact. | Two reserved slot names; three-component references in the source grammar (§6.3 rules 8–9); state references must not derive edges (rule 4). | **Decided 2026-11-07.** |

## 7. Syntax red team: simplicity and comprehension

| Challenge | Result / guardrail |
| --- | --- |
| “Does `review.state.plan` put a `plan` variable in every command?” | No. It is unavailable unless listed in the Summon's binding; source name and delivery target are unrelated. |
| “Does `initial = \"project.capture\"` mean ‘the project’s plan’?” | No. It means the entire captured tree. The public example uses `prepare.plan` specifically so narrowing/selecting project state is an ordinary explicit Summon operation. |
| “Is it a mutable global object?” | No. Each binding resolves to a content-addressed immutable value and one authoritative source fact. Documentation must say **temporal source, not shared state**. If fixture review still finds `state` misleading, rename the table to `flow`; do not restore `carry`. |
| “What does `previous` mean when workers finish in a different order?” | It is not recency. The static back-edge and LoopVisit lineage choose it; the selected ActivationResolution is durable. Document it as **previous occurrence**, not “last.” |
| “Can a consumer silently use whichever loop is current?” | No. Dynamic sources are qualified with their owning entry (`review.state.*` / `review.iteration.*`), and a Ritual has at most one loop in this slice. A second cycle is refused (§12). |
| “Is `review.state.plan` something `review` produced?” | No. It is the value `review` **received**, available from admission, and its provenance names the selected source fact. `review.plan` would be an ordinary output that `review` wrote. Documentation must say **input slot selected by the engine**. |
| “Why declare `kind` again?” | It makes the source invariant and diagnostics independent of selected branch. During implementation, test whether it can be inferred when both branches agree; disagreement must remain a definition error. |
| “Why is `max_visits` still on a Summon?” | It names the inferred recurrence entry/control budget; `state` names values. This keeps a loop stateless when it should be. |
| “Do I need input ports?” | No. A binding's target/env/stdin position remains its consumer-facing identity. Do not add ports without a concrete multi-delivery API requirement. |
| “How does a side branch see the right plan?” | It explicitly names `review.state.plan`; causal scope resolves the occurrence. If scope is not unique, validation refuses it instead of choosing by timing. |

### Adversarial execution cases

| Case | Required outcome | What would reveal a flawed design |
| --- | --- | --- |
| A side branch from review occurrence 1 is still running after occurrence 2 starts. | Its already-authorized binding retains occurrence 1's resolved source. A new binding in occurrence 2 resolves independently to occurrence 2's source. | Re-reading `review.state.plan` changes the side branch's bytes, or a value is chosen by completion time. |
| `fold` fails or does not resolve its `plan` slot. | No next `review` Activation using that state is authorized. A recovery route may receive explicit failure evidence, but not a made-up state value. | The scheduler runs review with a stale plan, a missing target, or a candidate failure artifact presented as resolved state. |
| The coordinator crashes after `fold` resolves but before review occurrence 2 launches. | Recovery reconstructs the selected `fold.plan` from the persisted prior `LoopVisit` and `ActivationResolution`; the new Waking receives identical resolved input identity. | Recovery searches storage/history for a latest `fold.plan`, or produces a different source identity. |
| A route requests the back edge after the visit ceiling. | Record the requested decision and exhausted terminal occurrence; do not create an Activation, Waking, or speculative `state` binding for occurrence `max + 1`. | A phantom binding or an unbounded continuation is observable. |
| A Ritual declares `review` and `repair` loops. | Definition refused before any GraphInstance is admitted. Independent loops are a non-goal (§12). | Either loop runs, or one is silently treated as acyclic. |
| The first state is produced by the lead-in chain `fetch → normalize → prepare`. | Occurrence 1 is not admitted until `prepare.plan` has resolved. The lead-in edge admits occurrence 1 only; the back edge admits later occurrences. `why` records the lead-in edge as occurrence 1's origin and the back edge as occurrence 2's. | Occurrence 1 runs before `prepare.plan` exists, the lead-in edge re-admits a later occurrence, or occurrence 1 waits forever on the back edge. |
| Any Summon in the lead-in chain fails or does not resolve its slot. | No `LoopVisit` and no `review` Activation are created. The failing Summon's own terminal occurrence explains the stop. | `review` runs with a missing or substitute initial value, or a visit 1 exists with no admitted Activation. |
| The coordinator crashes during loop occurrence 2, then resumes. | The lead-in chain is not re-run. Its resolutions are the same facts, and occurrence 2 is still admitted only by its back-edge obligation. | Resume re-wakes `prepare`, or counts its edge toward a later occurrence. |

All eight cases preserve the same rule: selection occurs while resolving a named binding against durable causality, before sandbox authorization. Neither a command nor a worker ever reads mutable scheduler state to discover its input.

Before grammar work, write the §8 fixtures using this syntax and give the sample alone to a reviewer unfamiliar with implementation. They must be able to explain what each command receives on rounds one/two, its source, and why `review.state.plan` is not an output of `review`. If not, revise the words/table name—not the causal invariant.

## 8. Reference Rituals and proof obligations

Write these as small real-binary fixtures before implementation. They replace the current fixture's reliance on ambient carried-value syntax; existing scheduler/exhaustion tests remain useful but must migrate to the approved surface.

1. **Stateless bounded retry.** A Summon routes back to itself under a bounded predicate, consumes `retry.iteration.number` and `retry.iteration.max_visits`, and declares no `state`. It needs `after = ["retry"]` to derive the self-edge, because a route target must already have a derived edge (`RouteTargetHasNoDerivedEdge`) and `route` excludes `policy`. Prove ordinary control recurrence works without a temporal source.
2. **Self-carried transcript.** An entry declares `state.transcript` with an invocation initial source and its own compatible output as `previous`. The second Activation receives the exact output of the first. Run it twice:
   - as a pure self-loop;
   - in a `review → decide → review` body, where `previous = "review.transcript"` must derive no second feedback edge (§6.3 rule 3).

   Prove restart and `why` show both exact origins.
3. **Externally folded plan.** `prepare` explicitly narrows `project.capture` to `prepare.plan`; `review.state.plan` selects that output on occurrence one and `fold.plan` thereafter. Prove the tree/source distinction, type compatibility, and explicit binding at review, fold, and report.
4. **Iteration-spanning side branch.** A side branch from occurrence one remains live while occurrence two begins. Prove its `review.state.plan` binding resolves to occurrence one and does not contaminate occurrence two.
5. **Two-loop refusal.** Pin both landed refusal paths so a later slice must lift them deliberately. No GraphInstance is admitted in either case.
   - Two cycles that each declare `max_visits` are refused by the "exactly one max_visits entry" check (`typed_control.rs:28`).
   - Two cycles with only one annotated are refused with `MultipleCycles`.
6. **Source-availability and grammar failures.** Reject each of these:
   - an `initial` Summon slot that is inside or reachable from the cycle;
   - a Gather slot as `initial`;
   - an edge from outside the cycle into a non-entry cycle member, including one derived from binding a lead-in slot;
   - a `previous` slot whose producer does not dominate the back-edge source;
   - a `<gather>.state.*` reference, or a Gather declaring `slots.state` or `slots.iteration`;
   - incompatible kinds, or a json shape that cannot be proven to refine the declared shape;
   - a missing output slot;
   - a state or iteration reference outside its causal scope;
   - a Summon declaring `slots.state` or `slots.iteration`.

   Also prove the following:
   - the entry binding its own `review.state.plan` derives no self-edge;
   - a route predicate on `review.iteration.number` parses as the iteration reference, not as field `number` of a slot named `iteration`;
   - `invocation.state.x` still parses as field `x` of an invocation argument named `state`.
7. **Lead-in chain admission.** `entries = ["fetch"]` and `fetch → normalize → prepare → review`, where `review` is the loop entry and not a Ritual entry. `prepare` resolves `plan` behind a gate the test controls. Prove each of these:
   - `review` occurrence 1 is not admitted before `prepare.plan` resolves;
   - occurrence 2 is admitted by the back edge alone, and `why` names those two different origins;
   - a failure anywhere in the chain creates no `LoopVisit` and no `review` Activation;
   - a stateless variant with the same chain and no `state` admits occurrence 1 from the lead-in edge;
   - a two-branch variant, `a → review` and `b → review`, waits for both before occurrence 1;
   - `review` binding `prepare.config` directly receives the identical fact on every occurrence;
   - resume during occurrence 2 does not re-run the chain.

For every fixture, assert the exact `ResolvedInputSet` source identities, `LoopVisit` linkage, route decision/obligation history, Waking count, and `why` projection. Worker completion permutation must not alter selected values or binding identities.

## 9. Implementation sequence after design approval

1. Amend `docs/typed-value-flow-design.md`. In `docs/bounded-recurrence-v1-contract.md`, replace the superseded `visit.*` carry portion with the approved qualified temporal-source model, and amend the loop-entry rule at :91 ("no other incoming edge") to the lead-in chain and admission-by-ordinal rules (§6.3 rule 1).
2. Choose the next authored schema version. Remove the obsolete `carry.*` and `visit.*` grammar and the reserved producer name `visit`. Add the `state.<name>` declaration and the three-component `<entry>.state.<name>` and `<entry>.iteration.<field>` references, with the reserved slot names `state` and `iteration`. This touches more than the parser:
   - `ValueSource` and its `Display` form;
   - `SlotRef`-only input `from` parsing;
   - `ValuePath` field projection in route predicates (§6.3 rule 8);
   - record encoding of resolved sources;
   - `why` rendering;
   - edge derivation in `derive_edges` and `legacy_input_projection`, and join checking in `check_structured_joins` (`typed_control.rs:229`), all of which must recognize the state/iteration source variant (§6.3 rule 4).
3. Refactor grammar AST, normalization, graph validation, and static type checking around temporal input selectors. Do not preserve old parser compatibility because GIWRI has not released publicly. Graph validation must lift two landed refusals for lead-in edges into the loop entry: the cycle-entry-must-be-a-Ritual-entry check (`typed_control.rs:74`), and `EntryHasIncomingEdge` for that case (`graph_structural.rs:950`). It must add the `previous` dominance check (§6.3 rule 3).
4. Refactor resolved-input construction so recurrence selection produces an ordinary exact binding source. **Scheduler admission changes are required:**
   - `prepare_visit_in_scope` (`scheduler.rs:1728-1757`) must implement admission by ordinal (§6.3 rule 1). Occurrence 1 requires all lead-in edges and ignores the back edge, without requiring the entry to be selected as a Ritual entry. Occurrence n>1 requires only the back-edge obligation from n−1, and the unscoped-activation fallback must not apply to lead-in edges.
   - `activation_origin` (`scheduler.rs:1995`) must record the lead-in edges for occurrence 1 and the back edge for n>1. `ResumeOriginMismatch` checks must agree.
   - `first_loop_visit` (`scheduler.rs:1166`, `awaken_command.rs:1169`) must mint `LoopVisit` 1 only when occurrence 1 is admitted, not when the cycle is merely reachable.
   - **Record schema bump.** `LoopVisit` refuses an `ActivationResolution` origin on ordinal 1 and requires that origin to name the previous visit (`loop_visit_record.rs:69-77`, `:713-725`). It needs a lead-in resolution origin with no visit, and `EdgeBindingSourceReference::VisitValue` needs the matching change.

   Keep the `RouteDecision`, `EdgeObligation`, `TerminalOccurrence`, continuation/recovery, and exhaustion record invariants unless the new model proves a specific field insufficient. `EdgeObligation` already carries `source`, `target`, and `visit`, which is enough to distinguish lead-in from back-edge obligations durably.
5. Update `why`, `report`, resume recovery, exact-reuse eligibility, and typed-reference traversal to name the selected source explicitly.
6. Replace the bounded-review example with the approved public reference Ritual(s); migrate the existing real-binary recurrence/exhaustion tests and add all §8 fixtures.
7. Run formatting, rules, focused real-binary tests, full workspace tests, coverage, duplication, and CI. A grammar change must not be presented as complete until the quality preflight and screenshot jobs also pass.

## 10. Completion criteria

This pass is complete only when:

- the source algebra distinguishes GraphInstance capture trees, invocation values, ordinary producer slots, and engine-produced iteration metadata without invented namespaces;
- every recurrent value is represented as one named temporal source and resolves through an exact explicit consumer binding, never ambient downstream state;
- stateless recurrence is first-class;
- iteration number and iteration limit are explicit typed inputs with an unambiguous loop scope;
- a Ritual with more than one cycle is rejected at definition time, with a refusal fixture;
- a loop can be entered after a lead-in chain of ordinary Summons. Its occurrence 1 is admitted by the lead-in edges once their slots resolve, later occurrences only by the back edge, and the chain never re-runs or re-admits, including across resume;
- self-carry and different-producer carry have precise normalized forms and durable `why` chains;
- the comparative decision records and reference Rituals demonstrate why the model is preferable to mutable shared workflow state, replay-local state, and arrival-order channels;
- the revised grammar, implementation, tests, and documentation pass the repository's complete quality gate.

## 11. Review findings — 2026-10-13

The proposal has a sound goal—make every recurrent input explicit and resolve it through durable causal history—but is **not ready for implementation**. The following design issues must be resolved first.

### Major: recurrence state ownership is still undecided

The proposed `state.<entry>.<name>` source is a loop-wide temporal namespace. The plan explains that it is immutable and requires an explicit consumer binding, but does not compare it against the alternative that better matches the intended accumulator model: put the initial/previous selector on the accumulator's own input binding, then let downstream Summons consume ordinary outputs through the causal activation graph. The alternatives table rejects repeating selectors on every consumer as duplicative, but that does not address a selector declared once at the accumulator and ordinary producer-slot bindings elsewhere.

Resolve this ownership choice before settling the surface grammar. Evaluate both models against a self-updating transcript, an externally folded plan, a stateless recurrence, and side branches. Explain how each exposes exact source provenance without ambient state.

> **Resolved 2026-11-07 (§13.1).** Both models resolve to the same facts for the transcript, stateless, and side-branch cases. They differ at a non-entry consumer of the occurrence's selected value, such as `report`: the accumulator-owned model forces an unguaranteed pass-through copy. Decided: the loop-wide model, spelled owner-first as an engine-selected input slot `<entry>.state.<name>`.

### Major: independent-loop occurrence pairing is unspecified

The plan's two-loop convergence example names `state.review.plan` and `state.repair.plan`, but does not define which occurrences of those loops may feed one consumer when they advance independently. The current engine admits one loop and keys a join to one cycle visit; the proposal's claim that independently qualified state values can converge therefore requires additional scheduler and durable-identity semantics.

Either define a deterministic pairing rule derived from causal obligations, including cases where one loop has advanced while the other has not, or explicitly defer cross-loop convergence. Never pair by completion order, ordinal coincidence, or a global latest-value lookup.

> **Resolved 2026-11-07 (§13.2).** Deferred. Independent loops are a non-goal (§12), and a second cycle remains refused by the landed checks. §8 fixture 5 is now a refusal test.

### Major: value dependencies and control admission are conflated

The proposal says a state declaration creates no edge, while also relying on its `initial` source to authorize the first recurrence occurrence and on state bindings to determine join requirements. Specify separately:

- which control obligation admits each Activation;
- which exact producer resolution makes each bound value available;
- which incoming obligations a join must await; and
- how an initial-source dependency admits occurrence one without re-admitting later occurrences.

Until these rules are explicit, it is unclear how authored bindings produce the scheduler's required edges and join set.

> **Resolved 2026-11-07 (§13.3, §13.5), pending re-review.** §6.3 rules 1–4 now separate the two concerns:
> - **Admission.** It comes from ordinary graph structure, not from `state`. The loop entry's lead-in edges admit occurrence one only, as an AND over all of them. The back-edge obligation alone admits occurrences n>1.
> - **Value availability.** The selected slot must have resolved, which is the ordinary slot guarantee.
> - **Edges.** A state declaration contributes at most a lead-in edge (from `initial`) and the back edge (from a `previous` on the back-edge source). State references derive no edge.
>
> Joins elsewhere are unchanged: AND-joins derive from required bindings within one cycle visit (`docs/bounded-recurrence-v1-contract.md` §"joins"). §9 step 4 lists the required scheduler changes.

### Moderate: `json` shape compatibility needs a rule

The static rules require source `kind` compatibility, but two `json` values may have different declared shapes. Define the effective shape of a temporal source and require both its initial and recurrent values to satisfy it. Include the constraints needed for environment delivery; uncertain compatibility should fail during Ritual validation.

> **Resolved 2026-11-07, pending re-review.** §6.3 rule 3 makes the declaration's `shape` the effective shape and requires both `initial` and `previous` to refine it. §3.1 fixes the iteration shapes.

### Minor: the specimen omits writable output bindings

The complete Ritual declares output slots for `review`, `summarize`, `check`, `decide`, and `fold`, but does not give those Summons writable `/out/` bindings. Add the required bindings before presenting the specimen as executable or complete.

> **Resolved 2026-11-07.** §6.2 now gives every slot-producing Summon a `/out/` create binding. It also drops redundant policy edges that input bindings already derive.

These findings supersede the earlier statement that the design pass was complete. Keep this plan proposed until the major findings are resolved and the revised examples pass an independent comprehension review.

## 12. Non-goals

- Replacing GIWRI with a Temporal replay kernel or LangGraph-style mutable state/checkpoint runtime.
- Making `project.capture` a generic key/value namespace or permitting host-path value identity.
- Selecting a value by wall-clock recency, worker completion order, UUID ordering, or global "latest slot" lookup.
- General arbitrary loops, nested loops, remote-worker dispatch, alternative-subset joins, or dynamic graph expansion in this design pass.
- **Independent loops.** This includes more than one cycle in a Ritual, and any convergence of values or obligations from two loops. A second cycle stays refused, by the single-`max_visits` check or by `MultipleCycles`. Cross-loop occurrence pairing is left to a later slice, which must define it from causal obligations.
- Rewriting sound scheduler/provenance semantics merely because the authored input surface changes.

## 13. Owner decisions — 2026-11-07

These decisions were made after a second review against the landed code (`origin/main` at `994cea84`). They are folded into §§3, 4, 6–10 above, and the §11 findings carry resolution notes. A blind review of that first fold found 11 defects (§13.5), which are now folded too. Per the fold rule, the second fold needs its own independent re-review before this plan can be authorized. It touched §6.3 rules 1–4 and 8, §8 fixtures 1, 2, 5–7, and §9 steps 1–4.

### 13.1 Ownership: an owner-first engine-selected input slot

State is declared once on the loop entry (`state.<name> = { kind, shape?, initial, previous }`) and referenced owner-first as `<entry>.state.<name>`, alongside `<entry>.iteration.number` and `<entry>.iteration.max_visits`.

It is a special kind of slot: an **input** slot the engine selects at admission, not an output the Summon writes. Its provenance always names the selected source fact.

The accumulator-owned alternative was rejected because non-entry consumers of the occurrence's value, such as `report`, would have to consume an unguaranteed pass-through copy (§6.4). The top-level `state.<entry>.<name>` spelling was rejected because it reads owner-last.

### 13.2 Independent loops deferred

See §12. §8 fixture 5 is now a refusal test.

### 13.3 A loop may be entered after a lead-in chain

The owner's requirement: define an ordinary Ritual entry Summon, run two or three sequential Summons, and only then enter the loop. The loop entry therefore need not be a Ritual entry, and its first occurrence is admitted by its lead-in edges (§6.3 rule 1).

The lead-in chain is ordinary graph structure, independent of `state`. A stateless loop may have one. `initial` may name any lead-in slot. Ordering follows from data availability: occurrence one is not admitted until that slot has resolved at the named reference. This lifts the landed `carry.first` restriction, the cycle-entry-must-be-a-Ritual-entry rule, and the contract's "no other incoming edge" sentence.

Lead-in edges admit occurrence one only. When there are several, occurrence one waits for all of them. That AND-join is the proposed default; see §13.6. Later occurrences are admitted only by the back edge (§8 fixture 7).

### 13.4 Findings from the 2026-11-07 code review, folded

- **Grammar collision.** Three-component references collide with `ValuePath` field projection in route predicates, and input `from` accepts only two-component `SlotRef`s. Resolved by §6.3 rule 8 and §9 step 2.
- **No self-edge.** A state reference must derive no edge, or the entry binding its own state would be inferred as a self-loop (§6.3 rule 4).
- **Iteration shapes.** Fixed in §3.1: `number` is `1..=M`, where `M` is the `max_visits` argument's declared maximum. Today it is hard-coded as `1..=100`.
- **Specimen.** It lacked `/out/` bindings and carried redundant policy edges. Fixed in §6.2.

### 13.5 Findings from the blind review of the first fold, folded

| Severity | Finding | Resolution |
| --- | --- | --- |
| Major | The specimen is refused by the landed cycle-entry-must-be-a-Ritual-entry rule and `EntryHasIncomingEdge`; only `carry.first` was lifted. | §6.3 rule 1 lead-in chain; §9 steps 1 and 3. |
| Major | The scheduler AND-joins all incoming edges into the entry. Occurrence 1 waits forever on the back edge, while unscoped lead-in activations re-satisfy every later occurrence. `activation_origin` and `first_loop_visit` are also wrong. | §6.3 rule 1 admission by ordinal and visit creation; §9 step 4. |
| Major | `previous` on a non-back-edge-source producer derives a second feedback edge, which cycle inference refuses as `AmbiguousBackEdge`. This breaks the self-updating transcript in any body larger than a self-loop. | §6.3 rule 3 dominance rule; edge only from the back-edge source; §8 fixture 2. |
| Moderate | The `LoopVisit` schema refuses a resolution origin on ordinal 1. | §9 step 4 names the schema bump. |
| Moderate | Two annotated loops are refused by the single-`max_visits` check, not `MultipleCycles`. | §8 fixture 5 pins both. |
| Moderate | Direct lead-in bindings on the entry, and multiple lead-in edges, were unspecified. | §6.3 rule 1: allowed on the entry with the same fact on every occurrence; AND for occurrence 1. |
| Moderate | The reservation missed Gather slots and invocation names. | §6.3 rule 8. |
| Minor | A Gather `initial` cannot run in V1. | Deferred (§6.3 rule 2). |
| Minor | "Once per continuation" was the wrong scope. | "Once per loop scope" (`scope_continuation`). |
| Minor | A route-only self-retry needs `after`. | §8 fixture 1. |
| Minor | §9 touch-points omitted `derive_edges`, `legacy_input_projection`, and `check_structured_joins`. | §9 step 2; §6.3 rule 4. |

### 13.6 Open questions for the owner

1. **Several lead-in edges.** Confirm the AND-join default for multiple lead-in edges into the loop entry (§6.3 rule 1).
2. **Lead-in values in the loop body.** Should a non-entry loop member, for example `fold`, be able to bind a lead-in slot such as `prepare.config` directly? Today that edge into a non-entry member is refused (`MultipleEntries`), and this plan keeps the refusal. The only workaround is for the entry to bind it and re-emit it as an output slot. That is the same unguaranteed pass-through copy that §6.4 counts against the accumulator-owned model, which argues for allowing it. Allowing it would need a rule that such edges are value-only, contributing no admission obligation for any occurrence.
