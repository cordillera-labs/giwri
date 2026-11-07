# Plan: redesign recurrence as explicit causal input dataflow

**Date:** 2026-10-10
**Status:** Proposed design pass, **rebasing**. On 2026-11-07 the owner adopted pull-based control: consumer-declared admission, `agent-plans/2026-11-07-consumer-declared-admission.md`. That plan lands first. This plan's §6.3 rules 3, 4, 7, and 12, its §6.5 scope table, and its specimens will be restated on it; see that plan's §8 for what carries over. Do not review or extend the push-style rules below in the meantime. Implementation is **not authorized**.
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

The owner-first spelling `<entry>.iteration.<field>` reads like every other `<producer>.<slot>` reference and names which loop the value belongs to. A Ritual may contain several sequential and nested loops (§6.5), so the qualifier is required: inside the `implement` loop, `prep.iteration.number` is the feature round and `implement.iteration.number` is the attempt. A consumer still needs one causal scope for the named entry. A join reached from incompatible occurrences of that entry is refused rather than resolved to one of them.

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

- **initial source** — an invocation value, the GraphInstance capture tree, or a resolved slot of a lead-in Summon or of an enclosing context: one of the Summons that run before the loop is entered (§6.3 rules 2 and 5). A lead-in slot is an ordinary data dependency. Occurrence one is admitted only after that slot has resolved, which is the guarantee slots already provide, and the lead-in never admits a later occurrence;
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
2. **Initial-source vocabulary.** The closed source classes are invocation, `project.capture`, and resolved lead-in Summon slots. Gather is deferred (§6.3 rule 5). `project.capture` remains one tree; a narrower later observation requires an explicit Capture Summon slot.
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

The entry name is part of the source identity, so `review.state.plan` names one loop's value. In a Ritual with several loops, `plan.state.draft` and `implement.state.work` are distinct sources (§6.5). This removes the misleading `visit.*` ambient appearance and any global-current-value inference.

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
# fetch -> normalize -> prepare works the same way (§6.3 rule 2).

[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
# Control into a loop is explicit (§6.3 rule 4): this lead-in edge admits
# occurrence 1 only. `initial = "prepare.plan"` is a value reference and
# derives no edge. `review` is not a Ritual entry.
after = ["prepare"]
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
# `report` is outside the loop. `decide.assessment` is a value reference
# across the loop boundary, so the exit edge `decide -> report`, which
# decide's route targets, is declared explicitly.
after = ["decide"]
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

`previous` never means most recently completed work. It means the one statically proven producer occurrence in the immediately preceding `review` occurrence within the same parent occurrence. A side branch from occurrence one may still run while occurrence two starts; it cannot affect `review.state.plan` unless it is the declared `previous` producer and the causal back-edge awaits it.

### 6.3 Static rules

Terms used below:
- **Loop:** a bounded recurrence component with one **loop entry** (the Summon carrying `max_visits`) and one **back edge** into it.
- **Acyclic skeleton:** the derived control graph with every inferred back edge removed. Rule 1 guarantees it is a DAG.
- **Context of a Summon:** its innermost enclosing loop, or the root if it is in no loop.
- **Occurrence:** one visit of a loop, identified by its path of enclosing occurrences (§6.5).

1. **Loops form a properly nested forest.** A Ritual may contain any number of loops, provided that any two loops are either disjoint or one is strictly inside the other. This replaces the first-slice single-cycle proof in `crates/giwri-ritual/src/recurrence.rs`.
   - **Inference.** Inference is recursive.
     - Take each nontrivial strongly connected component of the derived control graph. A self-edge counts as a component.
     - Exactly one Summon in it may be a Ritual entry or have an incoming edge from outside the component. That Summon is the loop entry, and it must carry `max_visits`.
     - Exactly one edge into the entry from inside the component must leave no cycle through the entry once removed. That edge is the back edge.
     - Remove the back edge and repeat on the strongly connected components that remain inside, to find the nested loops.
     - The landed `acyclic_without` test (`recurrence.rs:158`) checks whole-component acyclicity. It becomes "no cycle through the entry".
   - **Refusals.** A cycle with no `max_visits` entry is `UnboundedCycle`. A component entered at more than one Summon is `MultipleEntries`; that is an irreducible or overlapping loop. An ambiguous back edge is `AmbiguousBackEdge`. A Summon heading two loops is refused. So is a `max_visits` outside any loop.
   - **Loop entries need not be Ritual entries.** This lifts the landed requirement that the cycle entry be a declared Ritual entry whose "only legal incoming edge is the inferred back edge" (`typed_control.rs:74`), and the matching sentence in `docs/bounded-recurrence-v1-contract.md:91`. A loop entry that *is* a Ritual entry has no lead-in edges.
   - **Siblings must be sequential.** Two sibling loops (loops with the same parent) must be ordered in the acyclic skeleton: one reachable from the other. Parallel sibling loops, on separate fork branches, are refused in this slice (§12).
   - `state.<name>` and the `<entry>.iteration.*` facts belong only to a loop entry.
2. **Lead-in edges and admission by ordinal.**
   - **Definition.** A **lead-in edge** of loop `L` is any derived edge into `L`'s entry whose producer is not a member of `L`. It may come from `after`, `policy`, or a route target. Its producer lies in `L`'s parent context, or in an earlier sibling loop through that loop's exit (rule 3).
   - Members of `L` other than its entry accept no derived edge from outside `L` (`MultipleEntries`). Values still reach them through value references (rule 4).
   - A **lead-in chain** is the acyclic run of Summons before the loop, for example `fetch → normalize → prepare`. It is ordinary graph structure, and a stateless loop may have one.
   - **Occurrence 1** of `L`, within one occurrence `A` of `L`'s parent (or within the root), is admitted when every lead-in edge into the entry has an obligation scoped to `A`. The back edge is ignored. With several lead-in edges, occurrence 1 waits for all of them (owner-confirmed AND-join, 2026-11-07).
   - That AND-join is keyed `(continuation, L entry, A, set of lead-in obligation IDs)`. It is a join across one parent scope, not one cycle visit. `check_structured_joins` must accept it, and the contract's join paragraph is amended to say so.
   - **Occurrence n>1** of `L` within `A` is admitted only by the back-edge obligation from occurrence n−1 within `A`. Lead-in obligations never count toward it. This replaces the scheduler's fallback that accepts unscoped activations inside any visit.
   - **A new parent occurrence restarts `L`.** Each new occurrence of `L`'s parent re-runs that parent's body. That includes `L`'s lead-in chain within the parent, so `L` restarts at ordinal 1 with a fresh budget.
   - **Lead-in failure closes the run.** Suppose a lead-in edge into `L` can never be supplied within `A`, because a lead-in Summon failed, closed, or was not selected. `L`'s occurrence 1 is then not admitted.
     - The scheduler records one **skipped entry Activation** scoped to `A`, with no `LoopVisit` of `L`, and a skipped `JoinDecision`.
     - That decision closes every lead-in obligation that did arrive as `blocked`, the contract's existing stranded-join handling. No `LoopVisit` of `L` is minted, and no Summon scoped to `L` is visited.
     - `first_loop_visit` returning nothing is therefore a normal outcome, not `LoopVisitUnavailable`.
     - `report` shows the blocked occurrences, and `why` names the failed lead-in.
   - **Resume.** Lead-in Activations are scoped to the parent occurrence `A`. Resume replays them from registered facts, once per GraphInstance continuation lineage, and never re-runs them to admit a later occurrence.
3. **Loop exits and the single continuation token.**
   - An **exit edge** of `L` is a derived edge from a member of `L` to a non-member. A Summon reached through an exit edge is scoped to `L`'s parent occurrence. The obligation records the exiting occurrence of `L` as its origin, as `report` is today.
   - A **continuation exit** is an exit edge from which the parent loop's back-edge source, or a later sibling loop's entry, is reachable in the acyclic skeleton.
   - **Exclusivity.** All continuation exits of `L` must leave from one routing Summon `X`, the loop's **exit decision**, or from `L`'s exhaustion arm (rule 12).
     - At `X`, every route arm that selects a continuation exit must be provably exclusive with every arm that selects an edge from which `L`'s back edge is reachable.
     - Provably exclusive means: distinct `eq` constants on the same output path, an explicit arm versus `otherwise`, or distinct dispositions.
     - Anything else is refused.
     - This guarantees one continuation token per parent occurrence. Without it, an inner side branch could reach the outer back edge twice and start two parent occurrences.
   - **Side branches.** An exit edge that is not a continuation exit is a side branch. It may run concurrently with later occurrences of `L`. It must not reach the parent's back-edge source or a later sibling's entry.
4. **Edges across loop boundaries are explicit; bindings across them are value references.**
   - **Within one context.** A binding derives an edge exactly as today when producer and consumer have the same context. "Context" means the same innermost loop, or both at root.
   - **Across a loop boundary.** A binding whose producer and consumer have different contexts derives **no** edge. Examples: a loop member reading a lead-in slot, a Summon after a loop reading a slot from inside it, or a later loop reading an earlier loop's output. Such a binding is a **value reference**.
     - Control across a loop boundary must be explicit: an `after`, `policy`, or route target on a derived edge.
     - Value references let `review` read `plan.draft` without `plan` routing to `review`, and let any loop member read a lead-in value. This answers the earlier §13.6 question 2 with yes.
     - **Proof obligation.** The value-reference producer `M` must dominate the consumer in the acyclic skeleton. Every edge on the path from `M` toward the consumer must be selectable only when `M` resolves (rule 6's resolved-only condition). So `M` has resolved before the consumer is admitted.
   - **State, iteration, and `previous`.** A binding of `<entry>.state.<name>` or `<entry>.iteration.*` never derives an edge, including the entry binding its own state, so there is no `entry → entry` self-edge. `previous` never derives an edge. A back edge must come from `after`, `policy`, or a route target, as in §8 fixture 1. Edge derivation therefore never depends on the inferred loop structure, which is what made the old `carry.next` edge circular.
   - **Implementation note.** Edge suppression must key on distinct source variants (state, iteration, and value reference), not on `is_reserved_producer()`. That predicate covers only `project` (`graph_structural.rs:789`, `:827`, `:842`).
5. **`initial`.** `initial` names an invocation value, `project.capture`, a resolved Summon slot (including an explicit Capture Summon's slot), or a value reference to a slot in an enclosing context. It is type-checked against `kind`.
   - **It may depend on an earlier Summon.** This lifts the landed restriction that `carry.first` "cannot depend on a prior Summon" (`typed_control.rs:505`). The producer must not be a member of `L`. Its binding is a value reference under rule 4 when contexts differ.
   - **Ordering.** Ordering comes from the lead-in edges, plus the rule-4 dominance proof that the producer resolved before occurrence 1.
   - **`project.capture`.** A direct `project.capture` initial means the whole captured tree. A narrower value comes from a Capture-consuming lead-in Summon.
   - **Deferred:** Gather sources. The V1 scheduler refuses non-Summon producers during traversal, and Gather slots carry no shape.
   - **Re-selection.** In a nested loop, `initial` is selected afresh for occurrence 1 of each parent occurrence. For example, `plan.state.draft` with `initial = "prep.brief"` takes the brief from the current `prep` occurrence.
6. **`previous`.** `previous` names an output slot of a member `P` of `L`. `P` must dominate `L`'s back-edge source in `L`'s body, which is `L`'s members in the acyclic skeleton, rooted at the entry. The entry always qualifies.
   - **Resolved-only.** Every edge on the path from `P` to the back-edge source, and the back edge itself when `P` is the source, must be selectable only when `P` resolves.
     - Selectable means: a default policy, `policy.resolved`, an `output` predicate, or `disposition = "resolved"`.
     - A failure-routed arm, such as retry-on-`execution_failed`, may not lie on that path. Otherwise the back edge could be taken with `P`'s slot unresolved, which today aborts at runtime with "the prior visit's carry output slot is unresolved" (`awaken_command.rs:2226`).
     - A loop that needs failure retry must carry its state through a Summon that has resolved.
   - **Deliberately stricter than necessary.** Under AND-joins, a non-dominating producer feeding a join before the back edge would also be safe. It is refused for a simpler proof.
   - **Selection and shape.** Its selected occurrence is the preceding visit within the same parent occurrence. It is type-checked against `kind`. For `kind = "json"`, the declaration's `shape` is the effective shape, and `initial` and `previous` must each refine it (`validate_refinement`). Every consumer, including `env` delivery, is checked against that shape. A json state without `shape` cannot be delivered by `env`. `shape` on a non-json state is refused, as for `carry` today.
7. **Scope of state and iteration references.**
   - **Where they may be used.** `<L>.state.<name>` and `<L>.iteration.*` may be consumed by:
     - `L`'s members;
     - Summons in nested loops inside `L`;
     - Summons reached from `L`'s exits within the same parent occurrence.

     Anything else is out of scope and refused.
   - **Resolution.** The engine resolves them by walking the consumer's causal ancestry (its obligation chain) to the unique occurrence of `L` within the consumer's parent occurrence. The value is that occurrence's selected fact or iteration number.
   - **Uniqueness.** Uniqueness follows from rule 3 and the join rules: a join never pairs tokens from different occurrences of one loop.
   - **Example.** After the `plan` loop, `review` may read `plan.iteration.number` (how many planning rounds this feature round took) and `plan.state.draft`.
8. **Reference grammar is syntactic.** A value source with three or more components whose second component is `state` or `iteration` is a three-component state or iteration reference, unless the first component is `invocation` or `project`. Both of those are already reserved producer names (`ritual.rs:1700`).
   - **Field projection.** Any fourth or later component is a JSON field projection: `review.state.plan.title` is field `title` of `review.state.plan`. `invocation.state.x` remains field `x` of an invocation argument named `state`.
   - **Validation.** Semantic validation then refuses references whose first component is not a loop entry. That covers Gathers, expansion sites, and non-entry Summons such as `fold.state.x` or `fold.iteration.number`.
   - **Reserved slot names.** `state` and `iteration` become reserved slot names for every slot-declaring producer (Summons and Gathers). They replace the reserved producer name `visit`.
   - **Parse sites.**
     - Input `from` and route predicate `source` paths (`ValuePath`) accept state and iteration references.
     - `stdin.from` accepts them.
     - `max_visits.from` refuses them, as it does every non-invocation source.
     - `initial` refuses them: a loop's initial value cannot be another loop's state.
     - `previous` refuses them, as it requires an output slot.
     - `publish.from` and expansion `collection` refuse them in this slice.
9. **The `state.` segment is required.** A state name may equal an output-slot name of the entry, as in a self-updating transcript where `state.transcript` has `previous = "review.transcript"`. `review.state.transcript` and `review.transcript` stay distinct.
10. **A state slot is an input slot.** No Waking writes it, it is not a `slots.*` declaration, and it is never a route site: no Summon "routes from" a state slot. Route predicates may read it as a value source. Its selected source facts appear in `ResolvedInputSet`, Waking provenance, `why`, reuse explanation, and typed-reference traversal, attributed to the selected source rather than to the entry.
11. **Budgets and the work ceiling.**
    - **Per-loop budget.** Each loop has its own `max_visits` argument, constrained to `1..=100` as today. The budget is frozen per GraphInstance and applies afresh within each parent occurrence.
    - **Work ceiling.** A Summon's worst-case Activation count is the product of the maximum budgets of its enclosing loops, using each argument's declared maximum. Validation refuses a Ritual whose summed worst case exceeds a documented GraphInstance Activation ceiling.
    - **Nesting depth.** Validation also refuses nesting deeper than a documented limit. Both constants are chosen during implementation and recorded in the contract. This is the static fan-out safety ceiling the contract already requires.
12. **Exhaustion is routable.** Today, requesting `L`'s back edge at the ceiling records the edge as requested but not admitted, plus an `exhausted` terminal occurrence. That path then closes.
    - **Declaring a handler.** `L`'s back-edge source may declare an **exhaustion arm**: the route rule `{ when = "exhausted", to = [...] }`, or the policy key `policy.exhausted = [...]`.
      - At most one may be declared.
      - Its targets need derived edges (`after`), and must lie outside `L`. Targeting `L`'s entry would be an unbudgeted continuation.
      - Validation checks after loop inference that the declaring Summon is the back-edge source. This is validation only, so it creates no derivation cycle.
    - **Evaluation.**
      - Ordinary arms are evaluated first.
      - If the selected set contains the back edge and the budget is spent, the back edge is recorded as requested but not admitted, exactly as today.
      - If an exhaustion arm exists, its targets are admitted in the same `RouteDecision` transaction. They are obligations whose origin is the final occurrence, marked with the cause `exhausted`.
      - Other selected side edges are admitted normally.
    - **Outcome.** A handled exhaustion records no `exhausted` terminal occurrence, just as a failed source with a selected recovery successor is not terminal. The handler path's eventual leaf determines the count. `report` lists handled exhaustions separately. `why` names the requested back edge, the ceiling, and the exhaustion arm.
    - **Values.** The handler targets are reached from the final occurrence. They may read that occurrence's state, iteration number, and slots: "the best plan so far" is `plan.state.draft` or the final `plan.draft`.
    - **As a continuation exit.** An exhaustion arm targeting a continuation exit counts as one under rule 3. It is exclusive with the exit decision by construction: it fires only when the back edge was requested, so the exit decision chose to continue.
    - **Resolved-only.** For rules 4 and 6, an exhaustion arm is resolved-only when the arm that selected the back edge is resolved-only. It fires only after that selection.
    - **No handler.** Behaviour is today's. In a nested loop the exhausted path closes, the parent occurrence's continuation token is lost, and the parent loop ends without reaching its back edge.

An entry can have `max_visits` without `state`; bounded retry, repeat-until, and iteration-aware commands remain first-class. A recurrent transcript is a `state` source whose `previous` is the entry Summon's own compatible output slot. A separate folder/merge Summon stays explicit in `previous`.

### 6.4 Why this is preferable to the alternatives

| Surface | Benefit | Failure or cost | Decision |
| --- | --- | --- | --- |
| Repeat `from = { initial = ..., previous = ... }` on every consumer binding | No new source vocabulary. | Duplicates one semantic relation across consumers; easy for one to drift; poor diagnostics. | Reject. |
| Keep `carry.plan` and `visit.plan` | Compact for one loop. | `visit` looks ambient; it hides that carry is a selector rather than input/output; unqualified names break at convergent loops. | Replace. |
| Accumulator-owned selector: `from = { initial = ..., previous = ... }` only on the entry's own input binding; every other Summon uses ordinary output slots | No new reference form; no scope proof for downstream value consumers. | No ordinary slot names "the value this occurrence used": it is `prepare.plan` on occurrence one and the previous `fold.plan` after. `fold` and `report` must therefore consume a pass-through copy the entry re-emits as an output (`review.plan`). Their input is then whatever the entry wrote, with no engine guarantee that it equals what the entry received. | Reject. `report` in §6.2 is the deciding case. |
| Top-level `state.<entry>.<name>` | Signals "not a producer output", like `invocation.*`. | Needs `state` and `iteration` reserved as producer names; reads owner-last, unlike every other slot reference. | Reject in favour of owner-first. |
| `<entry>.state.<name>` engine-selected input slot plus explicit binding at every consumer | One recurrence relation, declared once; every delivery explicit; owner-first like every `<producer>.<slot>` reference; the engine guarantees every consumer receives the identical selected fact. | Two reserved slot names; three-component references in the source grammar (§6.3 rules 8–9); state references must not derive edges (rule 4). | **Decided 2026-11-07.** |

### 6.5 Multiple and nested loops (owner decision 2026-11-07)

#### Occurrence identity is a path

A nested loop's occurrence belongs to exactly one occurrence of its parent. Identity is therefore a path, written `prep#2/plan#1` in `why` and `report`.

| Fact | Identity / scope after this change |
| --- | --- |
| `LoopVisit` | `(continuation, loop entry, parent LoopVisit or root, ordinal)`. The new `parent` field is the only structural addition. `budget` is per loop. The ordinal restarts at 1 in each parent occurrence. |
| Activation | Scoped to its innermost occurrence, which implies the full path. Lead-in and exit Summons are scoped to the parent occurrence. |
| `EdgeObligation` | Scoped to the innermost occurrence that contains both its source and its target. Its origin is the source Activation's full path. So `prep → plan` is scoped to `prep#k`, `plan → plan` to `prep#k/plan#n` (admitting `n+1`), and `plan → implement` to `prep#k` with origin `prep#k/plan#n`. |
| `JoinDecisionKey` | `(continuation, join Summon, scope occurrence, unordered set of required branch-root obligation IDs)`. This covers the lead-in join of §6.3 rule 2. |
| Route decision index | `(continuation, source Activation, route site, innermost occurrence)`. |
| Value references and state/iteration references | Resolved by walking the consumer's obligation ancestry to the unique matching Activation or occurrence (§6.3 rules 4 and 7). No new token field is needed. |

The `LoopVisit` and `EdgeBindingSourceReference` schemas change once, for all of the following:
- the parent path;
- lead-in resolution origins and Capture-observation origins on ordinal 1. Today ordinal 1 refuses an `ActivationResolution` origin and requires that origin to name the previous visit (`loop_visit_record.rs:69-77`, `:713-725`). An explicit Capture Summon yields `ValueSource::Capture` with no `ActivationResolution` (`awaken_command.rs:2626-2652`);
- the handled-exhaustion cause on `RouteDecision` obligations.

#### Nested specimen: a feature design-and-implement loop

The outer `prep` loop runs one feature round per occurrence. Inside it, a planning loop and then an implementation loop run in sequence, and `review` either accepts the feature or sends the feedback round to `prep`.

```toml
giwri_schema = "0.5.2" # illustrative; no parser change has been made

[ritual]
name = "feature"
entries = ["prep"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.argument.brief]
kind = "json"
shape = { type = "string", max_bytes = 4096 }

[ritual.argument.feature_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 5 }
default = 3

[ritual.argument.plan_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 5 }
default = 3

[ritual.argument.impl_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 5

# Outer loop: one feature round per occurrence. A Ritual entry, so its
# only incoming edge is the back edge from `review`.
[ritual.summon.prep]
command = ["scripts/prep"]
max_visits = { from = "invocation.feature_rounds" }
after = ["review"]
state.feedback = { kind = "json", shape = { type = "string", max_bytes = 4096 }, initial = "invocation.brief", previous = "review.feedback" }
input = [
  { from = "prep.state.feedback", target = "/in/feedback.json", access = "read" },
  { from = "prep.iteration.number", env = "FEATURE_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.brief = { path = "/out/brief", kind = "tree" }

# Inner loop 1: planning, a self-loop. Not a Ritual entry: `prep -> plan` is
# its lead-in edge, and `plan -> plan` is its back edge.
[ritual.summon.plan]
command = ["scripts/plan"]
max_visits = { from = "invocation.plan_rounds" }
after = ["prep", "plan"]
state.draft = { kind = "tree", initial = "prep.brief", previous = "plan.draft" }
input = [
  { from = "plan.state.draft", target = "/in/draft", access = "read" },
  { from = "plan.iteration.number", env = "PLAN_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.draft = { path = "/out/draft", kind = "tree" }
slots.verdict = { path = "/out/verdict.json", kind = "json", shape = { type = "object", fields = { next = { type = "enum", values = ["revise", "ready"] } } } }
route = [
  { when = { output = "verdict.next", eq = "revise" }, to = ["plan"] },
  { when = { output = "verdict.next", eq = "ready" }, to = ["implement"] },
  # Out of planning rounds: proceed with the best draft so far.
  { when = "exhausted", to = ["implement"] },
]

# Inner loop 2: implementation until the tests pass. The working tree is the
# whole captured project, which is a legitimate direct `project.capture`
# initial. Each feature round re-implements from the capture; carrying the
# work across feature rounds would be another `prep` state.
[ritual.summon.implement]
command = ["scripts/implement"]
max_visits = { from = "invocation.impl_rounds" }
after = ["plan", "implement"]
state.work = { kind = "tree", initial = "project.capture", previous = "implement.work" }
input = [
  { from = "implement.state.work", target = "/in/work", access = "read" },
  # A value reference out of the planning loop: the exiting plan occurrence of this feature round.
  { from = "plan.draft", target = "/in/plan", access = "read" },
  { from = "implement.iteration.number", env = "ATTEMPT" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }
slots.status = { path = "/out/status.json", kind = "json", shape = { type = "object", fields = { tests = { type = "enum", values = ["fail", "pass"] } } } }
route = [
  { when = { output = "status.tests", eq = "fail" }, to = ["implement"] },
  { when = { output = "status.tests", eq = "pass" }, to = ["review"] },
  { when = "exhausted", to = ["review"] },
]

# Back in the outer loop body. Every slot read here crosses a loop boundary,
# so each is a value reference; control arrives by the explicit `after`.
[ritual.summon.review]
command = ["scripts/review"]
after = ["implement"]
input = [
  { from = "plan.draft", target = "/in/plan", access = "read" },
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "plan.iteration.number", env = "PLAN_ROUNDS_USED" },
  { from = "implement.iteration.number", env = "ATTEMPTS_USED" },
  { from = "prep.iteration.number", env = "FEATURE_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.feedback = { path = "/out/feedback.json", kind = "json", shape = { type = "string", max_bytes = 4096 } }
slots.decision = { path = "/out/decision.json", kind = "json", shape = { type = "object", fields = { next = { type = "enum", values = ["accept", "revise"] } } } }
route = [
  { when = { output = "decision.next", eq = "revise" }, to = ["prep"] },
  { when = { output = "decision.next", eq = "accept" }, to = ["deliver"] },
  { when = "exhausted", to = ["escalate"] },
]

[ritual.summon.deliver]
command = ["scripts/deliver"]
after = ["review"]
input = [{ from = "implement.work", target = "/in/work", access = "read" }]

[ritual.summon.escalate]
command = ["scripts/escalate"]
after = ["review"]
input = [
  { from = "review.feedback", target = "/in/feedback.json", access = "read" },
  { from = "implement.work", target = "/in/work", access = "read" },
]
```

How the rules apply:

| Element | Rule | Effect |
| --- | --- | --- |
| Loops `prep ⊃ {plan, implement}` | 1 | `plan` and `implement` are sequential siblings inside `prep`. Removing `review → prep` exposes the two self-loops. |
| `prep → plan`, `plan → implement` | 2 | Lead-in edges. They admit `plan#1` and `implement#1` once per `prep` occurrence. Feature round 2 restarts both at ordinal 1, with fresh budgets. |
| `plan`'s ready/revise arms, `implement`'s pass/fail arms | 3 | Each loop's exit decision. Its continuation exit is exclusive with its back edge by distinct `eq`, so one token per feature round reaches `review`. |
| `plan.draft` read by `implement` and `review` | 4, 7 | Value references, resolved to the exiting `plan` occurrence of the same feature round. `plan` dominates both, and its edges toward them are resolved-only. |
| `plan.state.draft` initial `prep.brief` | 5 | Re-selected for `plan#1` from the current `prep` occurrence. |
| `when = "exhausted"` on `plan`, `implement`, `review` | 12 | Planning proceeds with the last draft. Implementation goes to review as-is. A feature that is still unaccepted after `feature_rounds` escalates. |
| Worst case | 11 | `prep` 5, `plan` 25, `implement` 50, `review` 5, `deliver`/`escalate` 1 each: 87 Activations. |

Admission trace for the first two feature rounds (`r` = revise, `ok` = ready/pass/accept):

```text
prep#1                      (Ritual entry)
prep#1/plan#1 r -> plan#2 ok          (lead-in prep#1 -> plan, then back edge)
prep#1/implement#1 .. #3 ok           (lead-in from the plan#2 exit)
prep#1 review r -> prep#2             (outer back edge; review.feedback becomes prep.state.feedback)
prep#2/plan#1 ...                     (restart: lead-in prep#2 -> plan, initial = prep#2's brief)
```

## 7. Syntax red team: simplicity and comprehension

| Challenge | Result / guardrail |
| --- | --- |
| “Does `review.state.plan` put a `plan` variable in every command?” | No. It is unavailable unless listed in the Summon's binding; source name and delivery target are unrelated. |
| “Does `initial = \"project.capture\"` mean ‘the project’s plan’?” | No. It means the entire captured tree. The public example uses `prepare.plan` specifically so narrowing/selecting project state is an ordinary explicit Summon operation. |
| “Is it a mutable global object?” | No. Each binding resolves to a content-addressed immutable value and one authoritative source fact. Documentation must say **temporal source, not shared state**. If fixture review still finds `state` misleading, rename the table to `flow`; do not restore `carry`. |
| “What does `previous` mean when workers finish in a different order?” | It is not recency. The static back-edge and LoopVisit lineage choose it; the selected ActivationResolution is durable. Document it as **previous occurrence**, not “last.” |
| “Can a consumer silently use whichever loop is current?” | No. Dynamic sources are qualified with their owning entry (`review.state.*` / `review.iteration.*`), and resolved through the consumer's causal ancestry to the unique occurrence of that loop within the consumer's parent occurrence (§6.3 rule 7). Parallel sibling loops, the case where that could be ambiguous, are refused (§12). |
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
| `prep` round 2 starts while a side branch from `prep#1/plan#2` is still running. | The side branch keeps its `prep#1/plan#2` values. `prep#2/plan#1` is admitted by the `prep#2 → plan` lead-in edge, with `initial` re-selected from `prep#2`'s brief. | `plan` round 1 of feature round 2 sees round 1's draft, or the side branch reaches `review` and starts a second `prep#2`. |
| The planning loop exhausts its budget. | `plan → plan` is recorded as requested but not admitted. The exhaustion arm admits `implement#1` with the final draft. No `exhausted` terminal occurrence is counted, and `report` lists one handled exhaustion. | The feature round silently ends, or `implement` receives a draft from an earlier planning occurrence. |
| Two loops on parallel fork branches. | Definition refused (§6.3 rule 1). | Their exits are joined by ordinal coincidence or arrival order. |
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
   - in a `review → decide → review` body, where `previous = "review.transcript"` derives no edge, and the back edge comes from `after` or `policy` (§6.3 rules 4 and 6).

   Prove restart and `why` show both exact origins.
3. **Externally folded plan.** `prepare` explicitly narrows `project.capture` to `prepare.plan`; `review.state.plan` selects that output on occurrence one and `fold.plan` thereafter. Prove the tree/source distinction, type compatibility, and explicit binding at review, fold, and report.
4. **Iteration-spanning side branch.** A side branch from occurrence one remains live while occurrence two begins. Prove its `review.state.plan` binding resolves to occurrence one and does not contaminate occurrence two.
5. **Loop-forest refusals.** Refuse at definition time, with no GraphInstance admitted:
   - two parallel sibling loops on separate fork branches;
   - overlapping cycles entered at two Summons (`MultipleEntries`);
   - a Summon heading two loops;
   - a cycle with no `max_visits` (`UnboundedCycle`);
   - nesting deeper than the documented limit;
   - a worst-case Activation count above the GraphInstance ceiling.

   The landed "exactly one max_visits entry" check (`typed_control.rs:28`) and `MultipleCycles` are removed. Their tests migrate to these cases.
6. **Source-availability and grammar failures.** Reject each of these:
   - an `initial` slot produced by a member of the same loop, or not dominating the entry in the acyclic skeleton;
   - a Gather slot as `initial`;
   - a derived edge from outside a loop into a non-entry member (a value reference to a lead-in slot is accepted; §6.3 rule 4);
   - a `previous` slot whose producer does not dominate the back-edge source;
   - a failure-routed arm, such as retry on `execution_failed`, on the path from a `previous` producer to the back edge (§6.3 rule 6);
   - a value reference whose producer does not dominate the consumer, or whose path is not resolved-only;
   - continuation exits from two different Summons of one loop, or exit and back-edge arms not provably exclusive (§6.3 rule 3);
   - an exhaustion arm on a Summon that is not the back-edge source, more than one exhaustion arm, or one targeting a member of its own loop;
   - `fold.state.x`, `fold.iteration.number`, or `initial = "review.state.x"`;
   - a `<gather>.state.*` reference, or a Gather declaring `slots.state` or `slots.iteration`;
   - incompatible kinds, or a json shape that cannot be proven to refine the declared shape;
   - a missing output slot;
   - a state or iteration reference outside its causal scope;
   - a Summon declaring `slots.state` or `slots.iteration`.

   Also prove the following:
   - the entry binding its own `review.state.plan` derives no self-edge;
   - `shape` on a non-json state is refused;
   - a route predicate on `review.iteration.number` parses as the iteration reference, not as field `number` of a slot named `iteration`;
   - `invocation.state.x` still parses as field `x` of an invocation argument named `state`.
7. **Lead-in chain admission.** `entries = ["fetch"]` and `fetch → normalize → prepare → review`, where `review` is the loop entry and not a Ritual entry. `prepare` resolves `plan` behind a gate the test controls. Prove each of these:
   - `review` occurrence 1 is not admitted before `prepare.plan` resolves;
   - occurrence 2 is admitted by the back edge alone, and `why` names those two different origins;
   - a failure anywhere in the chain creates no `LoopVisit` of `review`. It records one skipped `review` Activation scoped to the root with a skipped `JoinDecision`, the arrived lead-in obligations close as `blocked`, and the GraphInstance closes;
   - a stateless variant with the same chain and no `state` admits occurrence 1 from the lead-in edge;
   - a two-branch variant, `a → review` and `b → review`, waits for both before occurrence 1. With `a` resolved and `b` failed, the instance closes with `a → review` blocked, not hanging;
   - `review` binding `prepare.config` directly receives the identical fact on every occurrence;
   - resume during occurrence 2 does not re-run the chain.
8. **Nested feature loop.** Run the §6.5 specimen with scripted verdicts covering two feature rounds: planning revises once, implementation fails twice, and `review` revises then accepts. Prove each of these:
   - occurrence paths (`prep#2/plan#1`) and per-parent-occurrence ordinal restart with fresh budgets;
   - `plan.state.draft` re-selected from `prep#2`'s brief;
   - value references resolve to the exiting occurrence of the same feature round;
   - exactly one continuation token reaches `review` per feature round, even with a side branch from `plan` left running;
   - `why` and `report` render paths;
   - crash and resume inside `prep#2/implement#2` reproduces identical resolved-input identities.
9. **Routable exhaustion.** Run three cases:
   - planning exhausts and proceeds to `implement` with the final draft;
   - the outer loop exhausts and routes to `escalate`;
   - a loop without an exhaustion arm keeps today's `exhausted` terminal occurrence, and in a nested loop the parent loop ends without reaching its back edge.

   Prove no `exhausted` terminal is counted for a handled exhaustion, `report` lists handled exhaustions, and `why` names the arm. The landed test `recurrence_ceiling_closes_the_requested_back_edge_without_a_next_waking` remains the unhandled case.

For every fixture, assert the exact `ResolvedInputSet` source identities, `LoopVisit` linkage, route decision/obligation history, Waking count, and `why` projection. Worker completion permutation must not alter selected values or binding identities.

## 9. Implementation sequence after design approval

1. Amend `docs/typed-value-flow-design.md`. In `docs/bounded-recurrence-v1-contract.md`:
   - replace the superseded `visit.*` carry portion with the approved qualified temporal-source model;
   - amend the loop-entry rule at :91 ("no other incoming edge") to the loop-forest, lead-in, and admission-by-ordinal rules (§6.3 rules 1–2);
   - amend the obligation scope at :115 and the join key at :117 to occurrence paths (§6.5);
   - amend the exhaustion and outcome-counting rules at :115/:160 for exhaustion arms (§6.3 rule 12);
   - amend the `why`/`report` paragraph at :164.
2. Choose the next authored schema version. Remove the obsolete `carry.*` and `visit.*` grammar and the reserved producer name `visit`. Add the `state.<name>` declaration and the three-component `<entry>.state.<name>` and `<entry>.iteration.<field>` references, with the reserved slot names `state` and `iteration`. This touches more than the parser:
   - `ValueSource` and its `Display` form;
   - `SlotRef`-only input `from` parsing;
   - `ValuePath` field projection in route predicates (§6.3 rule 8);
   - record encoding of resolved sources;
   - `why` rendering;
   - edge derivation in `derive_edges` and `legacy_input_projection`, and join checking in `check_structured_joins` (`typed_control.rs:194`), all of which must recognize the state, iteration, and value-reference source variants (§6.3 rule 4);
   - the `exhausted` route predicate (`RouteWhen` accepts only `otherwise` as a string today) and the `policy.exhausted` key.
3. Refactor grammar AST, normalization, graph validation, and static type checking around temporal input selectors. Do not preserve old parser compatibility because GIWRI has not released publicly. Graph validation changes:
   - Replace single-cycle inference (`recurrence.rs`) with loop-forest inference (§6.3 rule 1).
   - Remove the single-`max_visits` check (`typed_control.rs:28`) and the cycle-entry-must-be-a-Ritual-entry check (`typed_control.rs:74`). `EntryHasIncomingEdge` (`graph_structural.rs:950`) only examines declared Ritual entries and needs no change.
   - Generalize `in_visit_scope` to rule 7.
   - Add the following checks:
     - value-reference classification;
     - the dominance and resolved-only proofs (rules 4 and 6);
     - continuation-exit exclusivity (rule 3);
     - exhaustion-arm placement (rule 12);
     - the work ceiling and nesting depth (rule 11).
4. Refactor resolved-input construction so recurrence selection produces an ordinary exact binding source. **Scheduler admission changes are required:**
   - Traversal (`scheduler.rs`) currently walks one cycle body. It must walk the loop forest, with occurrence paths as scopes (§6.5).
   - `prepare_visit_in_scope` (`scheduler.rs:1728-1757`) must implement admission by ordinal per parent occurrence (§6.3 rule 2). Occurrence 1 requires all lead-in obligations scoped to the parent occurrence and ignores the back edge, without requiring the entry to be selected as a Ritual entry. Occurrence n>1 requires only the back-edge obligation from n−1. The unscoped-activation fallback (`:1744-1747`) is replaced by ancestor-scope visibility for value references only, never for admission.
   - When occurrence 1 cannot be admitted, record the skipped entry Activation and skipped `JoinDecision` of rule 2. `decider.visit` must not record Skipped Activations for Summons scoped to an unadmitted loop.
   - `RouteDecision` admission must evaluate exhaustion arms in the same transaction that records the requested-but-unadmitted back edge (§6.3 rule 12).
   - `activation_origin` (`scheduler.rs:1995`) must record the lead-in edges for occurrence 1 and the back edge for n>1. `ResumeOriginMismatch` checks must agree.
   - `first_loop_visit` (`scheduler.rs:1166`, `awaken_command.rs:1169`) must mint `LoopVisit` 1 of each loop, per parent occurrence, only when that occurrence 1 is admitted. Returning nothing is a normal outcome.
   - **One record schema bump** covers all of §6.5:
     - the `LoopVisit` parent;
     - lead-in resolution and Capture-observation origins on ordinal 1;
     - path-scoped obligation and join keys;
     - the handled-exhaustion cause.

     Keep the `TerminalOccurrence`, continuation, and recovery invariants otherwise. Existing records remain readable under their own schema.
5. Update `why`, `report`, resume recovery, exact-reuse eligibility, and typed-reference traversal to name the selected source explicitly.
6. Replace the bounded-review example with the approved public reference Ritual(s); migrate the existing real-binary recurrence/exhaustion tests and add all §8 fixtures.
7. Run formatting, rules, focused real-binary tests, full workspace tests, coverage, duplication, and CI. A grammar change must not be presented as complete until the quality preflight and screenshot jobs also pass.

## 10. Completion criteria

This pass is complete only when:

- the source algebra distinguishes GraphInstance capture trees, invocation values, ordinary producer slots, and engine-produced iteration metadata without invented namespaces;
- every recurrent value is represented as one named temporal source and resolves through an exact explicit consumer binding, never ambient downstream state;
- stateless recurrence is first-class;
- iteration number and iteration limit are explicit typed inputs with an unambiguous loop scope;
- a Ritual may contain sequential and nested loops forming a proper loop forest; every other cyclic shape, including parallel sibling loops, is refused at definition time with fixtures;
- occurrence identity is a path, inner loops restart per parent occurrence with fresh budgets, and exactly one continuation token per parent occurrence reaches the parent's back edge;
- exhaustion is routable through one exhaustion arm per loop, recorded in the same decision transaction, with handled exhaustions excluded from `exhausted` terminal counts;
- a loop can be entered after a lead-in chain of ordinary Summons. Its occurrence 1 is admitted by the lead-in edges once their slots resolve, later occurrences only by the back edge, and the chain never re-runs or re-admits within one parent occurrence, including across resume; a failed lead-in closes the run with recorded blocked obligations;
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

> **Resolved 2026-11-07 (§13.2, revised by §13.7).** Sequential and nested loops are supported. Their occurrences pair through path identity and the single-continuation-token rule (§6.3 rules 1–3, §6.5). Parallel sibling loops, the only shape where independent occurrences would converge, stay refused (§12).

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
- Irreducible or overlapping cycles, remote-worker dispatch, alternative-subset joins, or dynamic graph expansion in this design pass. Sequential and nested loops are **in scope** (§6.5).
- **Parallel sibling loops.** Two loops on separate fork branches, and any join of their exits, stay refused. A later slice must define pairing from causal obligations (fork cohort plus parent occurrence), never from ordinals or arrival order.
- Rewriting sound scheduler/provenance semantics merely because the authored input surface changes.

## 13. Owner decisions — 2026-11-07

These decisions were made after a second review against the landed code (`origin/main` at `994cea84`). They are folded into §§3–4 and 6–12 above, and the §11 findings carry resolution notes. Two blind reviews of successive folds found 11 defects each (§13.5, §13.8). Both sets are folded, along with the nesting and exhaustion decisions (§13.7). Per the fold rule, this third fold needs its own independent re-review before the plan can be authorized. It rewrote §6.3 entirely, added §6.5, and changed §8 fixtures 2 and 5–9 and §9 steps 1–4.

### 13.1 Ownership: an owner-first engine-selected input slot

State is declared once on the loop entry (`state.<name> = { kind, shape?, initial, previous }`) and referenced owner-first as `<entry>.state.<name>`, alongside `<entry>.iteration.number` and `<entry>.iteration.max_visits`.

It is a special kind of slot: an **input** slot the engine selects at admission, not an output the Summon writes. Its provenance always names the selected source fact.

The accumulator-owned alternative was rejected because non-entry consumers of the occurrence's value, such as `report`, would have to consume an unguaranteed pass-through copy (§6.4). The top-level `state.<entry>.<name>` spelling was rejected because it reads owner-last.

### 13.2 Independent loops deferred (superseded by §13.7)

The first decision deferred all multi-loop shapes. §13.7 replaces it: sequential and nested loops are in scope, and only parallel sibling loops stay deferred.

### 13.3 A loop may be entered after a lead-in chain

The owner's requirement: define an ordinary Ritual entry Summon, run two or three sequential Summons, and only then enter the loop. The loop entry therefore need not be a Ritual entry, and its first occurrence is admitted by its lead-in edges (§6.3 rule 2).

The lead-in chain is ordinary graph structure, independent of `state`. A stateless loop may have one. `initial` may name any lead-in slot. Ordering follows from data availability: occurrence one is not admitted until that slot has resolved at the named reference. This lifts the landed `carry.first` restriction, the cycle-entry-must-be-a-Ritual-entry rule, and the contract's "no other incoming edge" sentence.

Lead-in edges admit occurrence one only. When there are several, occurrence one waits for all of them. The owner confirmed the AND-join on 2026-11-07. Later occurrences are admitted only by the back edge (§8 fixture 7).

### 13.4 Findings from the 2026-11-07 code review, folded

- **Grammar collision.** Three-component references collide with `ValuePath` field projection in route predicates, and input `from` accepts only two-component `SlotRef`s. Resolved by §6.3 rule 8 and §9 step 2.
- **No self-edge.** A state reference must derive no edge, or the entry binding its own state would be inferred as a self-loop (§6.3 rule 4).
- **Iteration shapes.** Fixed in §3.1: `number` is `1..=M`, where `M` is the `max_visits` argument's declared maximum. Today it is hard-coded as `1..=100`.
- **Specimen.** It lacked `/out/` bindings and carried redundant policy edges. Fixed in §6.2.

### 13.5 Findings from the blind review of the first fold, folded

Rule numbers in this table refer to the second fold's §6.3. The third fold rewrote and renumbered §6.3 (§13.8).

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
| Minor | "Once per continuation" was the wrong scope. | Superseded by §13.8: once per continuation lineage, scoped to the parent occurrence. |
| Minor | A route-only self-retry needs `after`. | §8 fixture 1. |
| Minor | §9 touch-points omitted `derive_edges`, `legacy_input_projection`, and `check_structured_joins`. | §9 step 2; §6.3 rule 4. |

### 13.6 Owner questions (both resolved)

1. **Several lead-in edges.** Resolved: the AND-join is confirmed (§6.3 rule 2).
2. **Lead-in values in the loop body.** Resolved yes by the nesting design. Any Summon may read a slot across a loop boundary as a value reference, which derives no edge and requires dominance and resolved-only paths (§6.3 rule 4). This is necessary for `review` to read `plan.draft`.

### 13.7 Multiple loops and routable exhaustion

**Requirement.** The owner wants a feature design-and-implement loop. It has three loops: planning, implementation, and review. Planning and implementation are self-contained and run in sequence. The review loop returns to a preparatory Summon that re-enters planning.

**Decisions.**
- **Loop forest.** Loops form a properly nested forest: any two loops are disjoint or one is strictly inside the other. Siblings must be sequential (§6.3 rule 1).
- **Path identity.** Occurrence identity is a path. Inner loops restart at ordinal 1, with fresh budgets, in each parent occurrence. All record schema changes happen once (§6.5).
- **Single continuation token.** One continuation token per parent occurrence, through one exit decision per loop (§6.3 rule 3).
- **Explicit control across loop boundaries.** Control is explicit there, and bindings across them are value references (§6.3 rule 4). This changes the landed rule that every binding derives an edge, but only for bindings that cross a loop boundary. Acyclic Rituals and same-context bindings are unaffected. It is the main judgment call in this fold.
- **Routable exhaustion.** Each loop's back-edge source may declare one exhaustion arm. A handled exhaustion is not a terminal occurrence (§6.3 rule 12).
- **Worked example.** §6.5 gives the owner's feature loop as the nested specimen.

### 13.8 Findings from the blind review of the second fold, folded

| Severity | Finding | Resolution |
| --- | --- | --- |
| Major | A failed lead-in left obligations unclaimed. `first_loop_visit` is called unconditionally, and a `None` from it is an error. The instance would never close. | A skipped entry Activation scoped to the parent occurrence, plus a skipped `JoinDecision`, marks arrived obligations as blocked. `None` becomes a normal outcome (§6.3 rule 2; §9 step 4; fixture 7). |
| Major | Dominance guarantees activation, not resolution. A failure-routed back edge reaches `next_loop_carries` with an unresolved slot and aborts at runtime. | The resolved-only path condition for `previous`, `initial`, and value references (§6.3 rules 4 and 6). Failure-routed arms on that path are refused (fixture 6). |
| Moderate | `previous` deriving an edge only from the back-edge source is circular: edges are derived before the loop is inferred. | `previous` never derives an edge. Back edges come from `after`, `policy`, or a route target (§6.3 rule 4). |
| Moderate | The lead-in AND-join crosses scopes. `check_structured_joins` refuses it, the join key assumed one visit, and lead-in edges are unscoped. | Lead-in obligations are scoped to the parent occurrence. The join is keyed by that scope, and `check_structured_joins` accepts it (§6.3 rule 2; §6.5). |
| Moderate | An explicit Capture Summon as `initial` had no record origin. | A Capture-observation origin is added to the schema bump (§6.5). |
| Minor | §9 step 3 claimed `EntryHasIncomingEdge` refuses the specimen. It only examines declared Ritual entries. | Corrected (§9 step 3). |
| Minor | The resume scope was misnamed `scope_continuation`. | "Once per continuation lineage", scoped to the parent occurrence (§6.3 rule 2). |
| Minor | The reference rule was semantic, but the parser is context-free. Several parse sites and fixture cases were missing. | Restated syntactically, with every parse site listed (§6.3 rule 8; fixture 6). |
| Minor | "Cannot be routed from" read ambiguously next to route predicates. | §6.3 rule 10. |
| Minor | The dominance rule is stricter than necessary. | Documented as deliberate (§6.3 rule 6). |
| Minor | Fixture 7 asserted an unconfirmed AND-join; `shape` on a non-json state was unspecified; a line citation was wrong. | AND-join confirmed; non-json `shape` refused; `typed_control.rs:194`. |
