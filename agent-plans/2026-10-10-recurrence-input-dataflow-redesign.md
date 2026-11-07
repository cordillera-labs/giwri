# Plan: redesign recurrence as explicit causal input dataflow

**Date:** 2026-10-10
**Status:** Proposed design pass — do not extend the current `0.5.1` recurrence grammar until this plan is closed.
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
{ from = "iteration.review.number", env = "ROUND" }
{ from = "iteration.review.max_visits", env = "MAX_ROUNDS" }
```

- `iteration.<entry>.number` is the one-based ordinal of the exact named recurrence occurrence that causally scopes this Activation.
- `iteration.<entry>.max_visits` is the immutable effective budget pinned at GraphInstance admission.
- They are engine-produced `json(integer)` values, recorded with the visit fact and included in resolved-input provenance like any other source.
- They are not mutable state, do not select values from earlier work, and do not imply a `visit.<anything>` namespace.

The entry-qualified spelling carries enough identity for independent recurrence components. A consumer still needs one causal scope for the named entry; a join reached from incompatible occurrences of that entry is refused rather than picking one.

### 3.2 Make carried state a named temporal source with explicit consumer bindings

A temporal source is neither a global state object nor a downstream output. It is a special source-selection rule declared on the recurrence entry and consumed only by ordinary explicit input bindings:

```text
state.<name>:
  first recurrence occurrence -> exact initial source
  later recurrence occurrence -> exact declared source from the immediately prior occurrence
consumer binding:
  delivery                    -> ordinary file/env/stdin adapter
```

The resulting value is visible only to Summons that explicitly bind its qualified source, such as `state.review.plan`. Other values use ordinary declared producer-slot bindings. The normal dynamic graph resolution maps a producer reference to the exact producer Activation in the relevant causal occurrence; it never chooses by timestamp, completion order, or a global/latest value table.

The normalized recurrence definition must retain both branches of this selector even if concise syntax later omits the common case:

- **initial source** — an invocation value, GraphInstance capture tree, or resolved producer slot available before visit one;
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
2. **Initial-source vocabulary.** The closed source classes are invocation, `project.capture`, Gather, and statically available resolved slots. `project.capture` remains one tree; a narrower later observation requires an explicit Capture Summon slot.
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
  { from = "state.review.plan", target = "/in/plan", access = "read" },
  { from = "iteration.review.number", env = "ROUND" },
  { from = "iteration.review.max_visits", env = "MAX_ROUNDS" },
]
```

The abbreviated fragment assumes `prepare` is the explicit Capture-consuming prelude shown in the complete specimen below. A Ritual may name `project.capture` directly as `initial` only when the **entire project tree** is genuinely its recurrent semantic value; that should be unusual and must never masquerade as a named project field.

`state.<name>` is declarative rather than a command-visible namespace. A Summon receives it only by naming the fully qualified source in one of its own `input`/`stdin`/future-argv bindings:

```toml
[ritual.summon.fold]
input = [
  { from = "state.review.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
  { from = "iteration.review.number", env = "ROUND" },
]
slots.plan = { path = "/out/plan", kind = "tree" }
policy.resolved = ["review"]

[ritual.summon.report]
input = [
  { from = "state.review.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

The entry name is part of the source identity. `state.review.plan` and `state.repair.plan` are different sources even if both are trees named `plan`; `iteration.review.number` and `iteration.repair.number` are likewise distinct typed integers. This removes the misleading `visit.*` ambient appearance and any global-current-value inference.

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
policy.resolved = ["review"]

[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
state.plan = { kind = "tree", initial = "prepare.plan", previous = "fold.plan" }
input = [
  { from = "state.review.plan", target = "/in/plan", access = "read" },
  { from = "iteration.review.number", env = "ROUND" },
]
slots.notes = { path = "/out/notes.json", kind = "file" }
policy.resolved = ["summarize", "check"]

[ritual.summon.summarize]
command = ["scripts/summarize"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
slots.summary = { path = "/out/summary.json", kind = "file" }
policy.resolved = ["decide"]

[ritual.summon.check]
command = ["scripts/check"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
slots.findings = { path = "/out/findings.json", kind = "file" }
policy.resolved = ["decide"]

[ritual.summon.decide]
command = ["scripts/decide"]
input = [
  { from = "summarize.summary", target = "/in/summary.json", access = "read" },
  { from = "check.findings", target = "/in/findings.json", access = "read" },
  { from = "iteration.review.number", env = "ROUND" },
  { from = "iteration.review.max_visits", env = "MAX_ROUNDS" },
]
slots.assessment = { path = "/out/assessment.json", kind = "json", shape = { type = "object", fields = { verdict = { type = "enum", values = ["revise", "done"] } } } }
route = [
  { when = { output = "assessment.verdict", eq = "revise" }, to = ["fold"] },
  { when = { output = "assessment.verdict", eq = "done" }, to = ["report"] },
]

[ritual.summon.fold]
command = ["scripts/fold"]
input = [
  { from = "state.review.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
  { from = "iteration.review.number", env = "ROUND" },
]
slots.plan = { path = "/out/plan", kind = "tree" }
policy.resolved = ["review"]

[ritual.summon.report]
command = ["scripts/report"]
input = [
  { from = "state.review.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

| Consumer binding | review occurrence 1 | review occurrence 2 | Why it cannot be ambiguous |
| --- | --- | --- | --- |
| `review` ← `state.review.plan` | `prepare.plan` resolved from Capture | `fold.plan` resolved in occurrence 1 | The entry's occurrence is part of the activating obligation. |
| `fold` ← `state.review.plan` | `prepare.plan` resolved from Capture | `fold.plan` resolved in occurrence 1 | `fold` is causally scoped by the `decide` descendant of exactly one review occurrence. |
| `report` ← `state.review.plan` | `prepare.plan` resolved from Capture | `fold.plan` resolved in occurrence 1 | `report` is routed by that occurrence's `decide`, not a global latest value. |
| any consumer ← `iteration.review.number` | integer `1` | integer `2` | It is an engine value on the same durable `LoopVisit` fact, not an environment default. |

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

`previous` never means most recently completed work. It means the one statically proven producer occurrence in the immediately preceding `review` lineage. A side branch from occurrence one may still run while occurrence two starts; it cannot affect `state.review.plan` unless it is the declared `previous` producer and the causal back-edge awaits it.

### 6.3 Static rules

1. A `state.<name>` declaration belongs only on the unique entry Summon of a statically recognized bounded recurrence component. The existing first-slice single-entry/single-back-edge proof remains the admission rule.
2. `initial` must be available before the entry's first Activation: invocation, `project.capture`, Gather, or a statically proved upstream resolved slot. It is type-checked against `kind`. A direct `project.capture` initial means the whole captured tree—not a project key or an implicit selection—and a narrower semantic value uses an explicit Capture-consuming prelude. Where initial is an upstream resolved slot, the graph must prove a single acyclic prelude edge that authorizes occurrence one only; it cannot race or coalesce with the recurrence back-edge.
3. `previous` must be a resolved slot emitted exactly once on the statically identified back-edge path. Its selected occurrence is the preceding visit in the same lineage; it is type-checked against `kind`.
4. `state.<entry>.<name>` may be consumed only by an Activation causally scoped by that recurrence occurrence. A consumer reached from two recurrence scopes must use explicit bindings for each source or a normal merger Summon; it cannot use an unqualified source.
5. `iteration.<entry>.number` and `.max_visits` are read-only `json(integer)` facts for that exact occurrence and require the same causal-scope proof as `state`.
6. A `state` declaration is not an output slot, does not create an edge, and cannot be routed from. Its selected source facts appear in `ResolvedInputSet`, Waking provenance, `why`, reuse explanation, and typed-reference traversal.

An entry can have `max_visits` without `state`; bounded retry, repeat-until, and iteration-aware commands remain first-class. A recurrent transcript is a `state` source whose `previous` is the entry Summon's own compatible output slot. A separate folder/merge Summon stays explicit in `previous`.

### 6.4 Why this is preferable to the alternatives

| Surface | Benefit | Failure or cost | Decision |
| --- | --- | --- | --- |
| Repeat `from = { initial = ..., previous = ... }` on every consumer binding | No new source vocabulary. | Duplicates one semantic relation across consumers; easy for one to drift; poor diagnostics. | Reject. |
| Keep `carry.plan` and `visit.plan` | Compact for one loop. | `visit` looks ambient; it hides that carry is a selector rather than input/output; unqualified names break at convergent loops. | Replace. |
| `state.<entry>.<name>` plus explicit binding at every consumer | One recurrence relation; every delivery explicit; source name includes owner. | Adds a small source namespace and needs clear immutable semantics. | **Recommend.** |

## 7. Syntax red team: simplicity and comprehension

| Challenge | Result / guardrail |
| --- | --- |
| “Does `state.review.plan` put a `plan` variable in every command?” | No. It is unavailable unless listed in the Summon's binding; source name and delivery target are unrelated. |
| “Does `initial = \"project.capture\"` mean ‘the project’s plan’?” | No. It means the entire captured tree. The public example uses `prepare.plan` specifically so narrowing/selecting project state is an ordinary explicit Summon operation. |
| “Is it a mutable global object?” | No. Each binding resolves to a content-addressed immutable value and one authoritative source fact. Documentation must say **temporal source, not shared state**. If fixture review still finds `state` misleading, rename the table to `flow`; do not restore `carry`. |
| “What does `previous` mean when workers finish in a different order?” | It is not recency. The static back-edge and LoopVisit lineage choose it; the selected ActivationResolution is durable. Document it as **previous occurrence**, not “last.” |
| “Can a consumer silently use whichever loop is current?” | No. Dynamic sources are qualified with their entry (`state.review` / `iteration.review`). A two-loop join has explicit bindings for both or is rejected. |
| “Why declare `kind` again?” | It makes the source invariant and diagnostics independent of selected branch. During implementation, test whether it can be inferred when both branches agree; disagreement must remain a definition error. |
| “Why is `max_visits` still on a Summon?” | It names the inferred recurrence entry/control budget; `state` names values. This keeps a loop stateless when it should be. |
| “Do I need input ports?” | No. A binding's target/env/stdin position remains its consumer-facing identity. Do not add ports without a concrete multi-delivery API requirement. |
| “How does a side branch see the right plan?” | It explicitly names `state.review.plan`; causal scope resolves the occurrence. If scope is not unique, validation refuses it instead of choosing by timing. |

### Adversarial execution cases

| Case | Required outcome | What would reveal a flawed design |
| --- | --- | --- |
| A side branch from review occurrence 1 is still running after occurrence 2 starts. | Its already-authorized binding retains occurrence 1's resolved source. A new binding in occurrence 2 resolves independently to occurrence 2's source. | Re-reading `state.review.plan` changes the side branch's bytes, or a value is chosen by completion time. |
| `fold` fails or does not resolve its `plan` slot. | No next `review` Activation using that state is authorized. A recovery route may receive explicit failure evidence, but not a made-up state value. | The scheduler runs review with a stale plan, a missing target, or a candidate failure artifact presented as resolved state. |
| The coordinator crashes after `fold` resolves but before review occurrence 2 launches. | Recovery reconstructs the selected `fold.plan` from the persisted prior `LoopVisit` and `ActivationResolution`; the new Waking receives identical resolved input identity. | Recovery searches storage/history for a latest `fold.plan`, or produces a different source identity. |
| A route requests the back edge after the visit ceiling. | Record the requested decision and exhausted terminal occurrence; do not create an Activation, Waking, or speculative `state` binding for occurrence `max + 1`. | A phantom binding or an unbounded continuation is observable. |
| `review` and `repair` loops converge. | A consumer may bind `state.review.plan` and `state.repair.plan` at distinct explicit targets once each required obligation is satisfied. A declaration needing one ambiguous "current plan" is rejected. | One loop overwrites the other's source, or lexical authoring order chooses a value. |
| The first state is produced by a `prepare` prelude. | The `initial = "prepare.plan"` dependency admits occurrence 1 only. The normal back edge admits later occurrences. | The prelude can re-admit a later occurrence or competes with the back edge. |

All six cases preserve the same rule: selection occurs while resolving a named binding against durable causality, before sandbox authorization. Neither a command nor a worker ever reads mutable scheduler state to discover its input.

Before grammar work, write the §8 fixtures using this syntax and give the sample alone to a reviewer unfamiliar with implementation. They must be able to explain what each command receives on rounds one/two, its source, and the behavior at a two-loop convergence. If not, revise the words/table name—not the causal invariant.

## 8. Reference Rituals and proof obligations

Write these as small real-binary fixtures before implementation. They replace the current fixture's reliance on ambient carried-value syntax; existing scheduler/exhaustion tests remain useful but must migrate to the approved surface.

1. **Stateless bounded retry.** A Summon routes back to itself under a bounded predicate, consumes `iteration.retry.number` and `iteration.retry.max_visits`, and declares no `state`. Prove ordinary control recurrence works without a temporal source.
2. **Self-carried transcript.** An entry declares `state.transcript` with an invocation initial source and its own compatible output as `previous`; the second Activation receives the exact first Activation output. Prove restart and `why` show both exact origins.
3. **Externally folded plan.** `prepare` explicitly narrows `project.capture` to `prepare.plan`; `state.review.plan` selects that output on occurrence one and `fold.plan` thereafter. Prove the tree/source distinction, type compatibility, and explicit binding at review, fold, and report.
4. **Iteration-spanning side branch.** A side branch from occurrence one remains live while occurrence two begins. Prove its `state.review.plan` binding resolves to occurrence one and does not contaminate occurrence two.
5. **Two-loop convergence fixture.** Two independent cycles converge on one consumer. Prove separately qualified `state.review.plan` and `state.repair.plan` inputs work when both are required, while an impossible single causal scope is refused.
6. **Source-availability failures.** Reject an initial source unavailable before occurrence one, a `previous` slot not on the unique back-edge path, incompatible kinds, a missing output slot, and a temporal-source reference outside its causal scope.

For every fixture, assert the exact `ResolvedInputSet` source identities, `LoopVisit` linkage, route decision/obligation history, Waking count, and `why` projection. Worker completion permutation must not alter selected values or binding identities.

## 9. Implementation sequence after design approval

1. Amend `docs/typed-value-flow-design.md` and replace the superseded `visit.*` carry portion of `docs/bounded-recurrence-v1-contract.md` with the approved qualified temporal-source model.
2. Choose the next authored schema version and remove obsolete `carry.*`/`visit.<carry>` grammar; add `state.<name>`, `state.<entry>.<name>`, and qualified iteration source parsing.
3. Refactor grammar AST, normalization, graph validation, and static type checking around temporal input selectors. Do not preserve old parser compatibility because GIWRI has not released publicly.
4. Refactor resolved-input construction so recurrence selection produces an ordinary exact binding source. Keep the existing `LoopVisit`, `RouteDecision`, `EdgeObligation`, `TerminalOccurrence`, continuation/recovery, and exhaustion record invariants unless the new model proves a specific field insufficient.
5. Update `why`, `report`, resume recovery, exact-reuse eligibility, and typed-reference traversal to name the selected source explicitly.
6. Replace the bounded-review example with the approved public reference Ritual(s); migrate the existing real-binary recurrence/exhaustion tests and add all §8 fixtures.
7. Run formatting, rules, focused real-binary tests, full workspace tests, coverage, duplication, and CI. A grammar change must not be presented as complete until the quality preflight and screenshot jobs also pass.

## 10. Completion criteria

This pass is complete only when:

- the source algebra distinguishes GraphInstance capture trees, invocation values, ordinary producer slots, and engine-produced iteration metadata without invented namespaces;
- every recurrent value is represented as one named temporal source and resolves through an exact explicit consumer binding, never ambient downstream state;
- stateless recurrence is first-class;
- iteration number and iteration limit are explicit typed inputs with an unambiguous loop scope;
- multi-loop convergence is either rejected or has an explicit, proven qualification model;
- self-carry and different-producer carry have precise normalized forms and durable `why` chains;
- the comparative decision records and reference Rituals demonstrate why the model is preferable to mutable shared workflow state, replay-local state, and arrival-order channels;
- the revised grammar, implementation, tests, and documentation pass the repository's complete quality gate.

## 11. Review findings — 2026-10-13

The proposal has a sound goal—make every recurrent input explicit and resolve it through durable causal history—but is **not ready for implementation**. The following design issues must be resolved first.

### Major: recurrence state ownership is still undecided

The proposed `state.<entry>.<name>` source is a loop-wide temporal namespace. The plan explains that it is immutable and requires an explicit consumer binding, but does not compare it against the alternative that better matches the intended accumulator model: put the initial/previous selector on the accumulator's own input binding, then let downstream Summons consume ordinary outputs through the causal activation graph. The alternatives table rejects repeating selectors on every consumer as duplicative, but that does not address a selector declared once at the accumulator and ordinary producer-slot bindings elsewhere.

Resolve this ownership choice before settling the surface grammar. Evaluate both models against a self-updating transcript, an externally folded plan, a stateless recurrence, and side branches. Explain how each exposes exact source provenance without ambient state.

### Major: independent-loop occurrence pairing is unspecified

The plan's two-loop convergence example names `state.review.plan` and `state.repair.plan`, but does not define which occurrences of those loops may feed one consumer when they advance independently. The current engine admits one loop and keys a join to one cycle visit; the proposal's claim that independently qualified state values can converge therefore requires additional scheduler and durable-identity semantics.

Either define a deterministic pairing rule derived from causal obligations, including cases where one loop has advanced while the other has not, or explicitly defer cross-loop convergence. Never pair by completion order, ordinal coincidence, or a global latest-value lookup.

### Major: value dependencies and control admission are conflated

The proposal says a state declaration creates no edge, while also relying on its `initial` source to authorize the first recurrence occurrence and on state bindings to determine join requirements. Specify separately:

- which control obligation admits each Activation;
- which exact producer resolution makes each bound value available;
- which incoming obligations a join must await; and
- how an initial-source dependency admits occurrence one without re-admitting later occurrences.

Until these rules are explicit, it is unclear how authored bindings produce the scheduler's required edges and join set.

### Moderate: `json` shape compatibility needs a rule

The static rules require source `kind` compatibility, but two `json` values may have different declared shapes. Define the effective shape of a temporal source and require both its initial and recurrent values to satisfy it. Include the constraints needed for environment delivery; uncertain compatibility should fail during Ritual validation.

### Minor: the specimen omits writable output bindings

The complete Ritual declares output slots for `review`, `summarize`, `check`, `decide`, and `fold`, but does not give those Summons writable `/out/` bindings. Add the required bindings before presenting the specimen as executable or complete.

These findings supersede the earlier statement that the design pass was complete. Keep this plan proposed until the major findings are resolved and the revised examples pass an independent comprehension review.

## 12. Non-goals

- Replacing GIWRI with a Temporal replay kernel or LangGraph-style mutable state/checkpoint runtime.
- Making `project.capture` a generic key/value namespace or permitting host-path value identity.
- Selecting a value by wall-clock recency, worker completion order, UUID ordering, or global "latest slot" lookup.
- General arbitrary loops, nested loops, remote-worker dispatch, alternative-subset joins, or dynamic graph expansion in this design pass.
- Rewriting sound scheduler/provenance semantics merely because the authored input surface changes.
