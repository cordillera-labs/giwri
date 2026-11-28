# Bounded recurrence: first control-flow design proposal

> **Superseded (2026-11-27).** This is a historical design record of the producer-routed (push) recurrence model: scheduler-evaluated `route` rules on the producer, `carry`, a single identified back edge, edge obligations, and structured-fork AND-joins. That model, its `giwri_schema = "0.5.1"` surface, and its record families have been removed from the codebase; nothing reads their histories. GIWRI now uses consumer-declared admission: each Summon declares its inputs and `when` condition, loop entries declare `max_visits`, `again`, and `state`, and the scheduler admits from recorded facts. See the [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) (§3.1, §4.4, §5, §8) and the rewritten [bounded-recurrence-v1-contract.md](bounded-recurrence-v1-contract.md). The text below is unchanged history.

**Status:** Historical design rationale, 2026-10-02. Its explicit region syntax was superseded by the owner-approved inline-Summon syntax in the producer-routed v1 contract, itself superseded on 2026-11-27 (above).
**Scope:** The smallest general bounded loop that can eventually host the plan-review process and an evaluator-driven revision workflow, using the extended slot/input-binding model proposed in `typed-value-flow-design.md`.
**Sequencing:** Design and implement this narrow control slice ahead of mapped fan-out if the owner retains the current priority. The roadmap currently places general M5 control after M4; this proposal does not silently change that roadmap.

## Why this is the next control slice

The plan-review workflow needs repeated review of *new immutable plan states*. One round reviews a plan, finalizes a review record, assesses convergence, and either completes or folds the findings into a new plan for another round. A repeated physical attempt at the same review is not that loop: the next review has new inputs and a new semantic Activation. The loop must stop on an explicit result or a hard budget, and an exhausted budget cannot mean approval.

At drafting time, the engine had useful pieces but no such traversal: `ValidatedRitual` rejected dependency cycles, and `scheduler::traverse` ordered a graph once and visited each ordinary Summon once. Its policy routed on terminal disposition; predicates over a typed result envelope were still reserved. `ExecutionContinuation`, `Activation`, resolution, and attempt records already distinguished continuation, semantic work, and physical work. The accepted recurrence design preserves those distinctions rather than turning the artifact graph into a cyclic dependency graph.

## Earlier structured-region model (authoring superseded)

The discussion and pseudocode in this section motivated the causal loop semantics. They are not the approved authoring surface: the graph now identifies the cycle/back edge, `max_visits` and `carry` live on its entry Summon, routes live on their source Summons, and joins derive from required bindings.

An authored recurrence region names an **entry Summon**, one **back-edge source**, a finite **maximum number of entry visits**, and named **loop-carried slots**. These follow the same typed slot and consumer input-binding rules as Ritual invocation arguments and Summon outputs. Each carried slot has a seed source for the first visit and a carried source for a later visit. The sources are exact declared value references. The back edge is control connectivity owned by the region; it is not an ordinary artifact dependency edge.

The body between entry and back-edge source is an ordinary acyclic declared graph. Scheduler-owned routing rules may route to the back-edge source, to a normal exit, to multiple parallel successors, or to a terminal attention/failure outcome. A Summon only executes its command and reports completion after its observations and produced values are durably recorded; it never chooses or dispatches successors. For the first slice, allow one live recurrence token in one region, one back edge, no nested regions, and no mapped expansion inside the region. These limits bound recurrence and join semantics, not ordinary fan-out from one decision. Later work can lift them by defining token identity and finite combined bounds.

Conceptual authoring shape, **not proposed TOML grammar**:

```text
region review_rounds:
    entry: review
    back_from: fold
    max_visits: invocation.max_review_rounds   # integer, constrained to 1..10
    slots:
        plan:    seed = project.capture.plan; carry = fold.plan
        history: seed = initial_empty_history; carry = append.history
    visit_number: json integer, engine-produced, one-based

    review -> finalize -> append -> assess
    assess("converged")       -> complete
    assess("continue")        -> fold -> region back edge
    assess("needs_attention") -> attention_required
```

The initial visit consumes each seed. Visit `n+1` consumes exactly the carried values selected after visit `n`; it never searches for a producer's latest output or refreshes `project.capture`. A later human edit would enter through an explicit Capture after a Vigil; neither human edits nor Vigils are needed for the first automated slice. The plan-review round finalizer still needs its own trusted in-graph placement; the loop mechanism does not grant the reviewer authority to finalize its own provenance.

### Visit and budget semantics

`max_visits` counts entries into the region, including the first. Its effective value may come from a typed invocation argument; the definition constrains it to a positive range beneath an engine maximum. Admission records the exact resolved integer. A successful stop decision on the last allowed visit succeeds. If that visit requests another recurrence, the engine records **exhausted** and creates no next entry Activation or Waking. **For the first slice, exhaustion closes that path as a distinct terminal control outcome; no authored recovery successor is admitted.** The last completed artifacts remain available for inspection. Failure and attention paths are distinct from exhaustion. A retry remains within its existing Activation and does not consume another region visit; per-Waking ceilings and retry policy still bound the physical work done during each visit.

Each recurrence creates a new Activation for every Summon it reaches. It resolves its own inputs and undergoes ordinary reuse planning. Even if the carried values equal the prior visit's values, the visit and its explanation remain distinct. A declared expansion site, when eventually admitted inside a region, would create a new expansion instance on each revisit as already required by control semantics.

### Scheduler-owned routing and typed branching

The logical scheduler owns control flow for a continuation. The first implementation has **one coordinator in the invoking process on the local machine** and a **bounded local executor pool** that can run independent selected branches concurrently; it needs no RPC, task service, daemon, leader election, or worker lease. The pool's capacity controls physical admission, not which edges the Ritual selects. The coordinator may be restarted through ordinary `resume`, reconstructing its frontier from durable facts rather than its prior memory. The pinned Ritual declares the permissible routes and predicates. The coordinator evaluates them once their required facts are final and admits the resulting **set of successor edges**. Later remote workers may execute Summons, but their completion notifications remain wake-up signals: routing reads authoritative persisted Activation fate, WakingResult, and resolved values, not a worker's proposed next node. The same logical decision contract need not imply a global scheduler serializing independent replica continuations.

Current V1 policy is authored beside the producer Summon and keyed by its terminal disposition. That is authoring placement, not execution authority for the command. Normalize existing disposition policy into scheduler-owned routing rules without changing its default or multi-successor behavior. A future graph-level authored syntax can make ownership clearer; its precise spelling is separate from the control semantics here.

Control policy sees three typed sources, each with its own availability rule:

| Source | Available when | Example branch |
| --- | --- | --- |
| Activation disposition and registered detail | The Activation has an authoritative terminal fate | `execution_failed` with `nonzero_exit`, `contract_failed` with `slot_missing`, `input_conflicted` |
| Governing physical attempt outcome | A known `WakingResult` is explicitly established as the basis of the terminal decision; never inferred from a missing result | exact exit code `2`, signal `11`, timeout, known sandbox/spawn failure |
| Named semantic values and fields | A declared input value is admitted or a producer slot has an authoritative `ActivationResolution` | `assessment.verdict == "revise"`, `assessment.score >= 80`, `invocation.model_tier == "high"`, `loop.visit_number == 3` |

Illustrative scheduler routing rules, **not proposed TOML syntax**:

```text
on execution_failed where detail.nonzero_exit.exit_code == 2 -> repair_inputs
on execution_failed where attempt.kind == signalled          -> inspect_crash
on execution_failed where detail.code == spawn_failed       -> report_sandbox_failure
on resolved         where assessment.verdict == "revise"    -> fold_and_recur
on resolved         where assessment.verdict == "converged" -> complete
```

Independent matches deliberately fan out. For example, a resolved result with a report may satisfy both `result.report_available -> upload_tracker` and `result.next_step == "continue" -> continue_execution`. The scheduler records both edges in one decision; the tracker upload and continuation may run on separate workers. Neither rule has priority, and neither branch's completion order affects which other branch was selected. If the upload is a selected in-Ritual branch, its terminal or ambiguous outcome remains part of the Ritual's unfinished frontier until settled; making it detached or best-effort would require an explicit separate contract. Because upload is an external effect, replay must follow the existing Publish/effect-attempt rules rather than assume a timed-out worker did not upload.

An exit code is a process observation, not the whole meaning of success: exit zero can still lead to `contract_failed`, and a valid negative JSON verdict can be `resolved`. A signal is distinct from an exit code. A known sandbox setup/spawn failure is distinct from a process that ran and was signalled. The policy uses the existing `Disposition`, registered detail code, and `WakingResult` outcome facts; it must not flatten all of them into a generic `failed` boolean. A failure-recovery route is selected from these authoritative outcome facts, not from whether its failed Waking happened to retain an evidence candidate. Optional evidence, if later admitted, is an input to the recovery Summon; that Summon can report a typed result if evidence presence should affect subsequent routing. If a Waking has no authoritative `WakingResult`, the outcome is ambiguous under existing recovery rules. There is no truthful `crashed = true` fact for a control predicate to read, and no automatic failure branch may run on that absence.

The policy is evaluated only after retry handling has settled the Activation's fate. Where it reads a physical outcome, the control decision must name the authoritative WakingResult governing that fate; earlier failed retries are available as history, but are not selected by recency or by scheduler order. Today's `TerminalDisposition` records the Activation and disposition without that basis link, so the control slice must establish it explicitly rather than assume it exists. A predicate asking for the *current* physical exit code is incompatible with exact substitution, which creates no current Waking. Definition validation should refuse that pairing, requiring the author to use `reuse = "never"` or route on a semantic result that exact reuse can supply. A branch on `resolved` or on a typed resolved value remains compatible with substitution.

For JSON output, the slot contract declares required named fields and their types. A control predicate may name a field by a bounded, statically checked path through that contract, such as `assessment.verdict` or `assessment.score`. The first predicate vocabulary should include equality against constrained strings/enums and bounded integer comparisons. A missing field, wrong type, or out-of-contract value causes `contract_failed` before an `ActivationResolution`; the predicate never treats it as false or falls through. This is a typed projection of an authoritative semantic value, not inspection of a retained output file or arbitrary JSONPath evaluation. If a nonzero process emits JSON, those bytes remain failure evidence under current semantics; a recovery Summon may receive them through an explicit `evidence-from` binding, but the failed producer has no resolved JSON slot to predicate on. The JSON-slot proposal predates the current `0.5.0` authored surface; admitting it requires an explicit later schema version.

The proposed predicate model evaluates all independent, unordered route rules against the final typed facts. Each matching rule contributes zero, one, or several declared successor edges; the scheduler unions them into one decision and may dispatch the resulting branches to different workers. The normalized rule, match, and edge sets are canonical sets: permutation of authored rule declarations, fact arrival, worker dispatch, and completion cannot change their meaning or the normalized definition identity. Source locations remain diagnostic metadata, not priority. An explicit `otherwise` rule applies only when none match. Without one, no match means an empty successor set: **this execution path ends**, not the whole Ritual. This default does not relabel a failed Activation as successful or approve an exhausted loop. Duplicate selection of one edge must resolve to identical typed bindings or be rejected as a control conflict; textual rule order never breaks a tie. Rules route control; they do not select, merge, or manufacture semantic output slots. Each successor's ordinary input bindings name exact admitted sources. If the workflow needs to choose one of several values, reconcile conflicting candidates, or compute a merged value, it runs an ordinary selector/merger Summon with an explicit result contract. The recorded decision names every matched rule, its evaluated typed facts, and the complete selected edge set. Existing disposition-only policies keep their current meaning and are not implicitly rewritten to this new fallback.

This is a deliberate choice within the predicate design space. An ordered first-match chain is compact but makes text order control meaning and cannot naturally fan out through independently matched rules. A statically disjoint switch is easier to audit but requires either proving disjointness or treating overlapping matches as errors. Unordered all-match rules with an unmatched fallback allow both exclusive routing and parallel fan-out; the constraints are finite declared targets, typed predicates, and deterministic conflict handling. The first predicate vocabulary should stay small: equality/membership for constrained scalar or enum slots, bounded integer comparisons, and explicit disposition/attempt-outcome tests. Boolean composition can be admitted only with a bounded, canonical expression tree; no arbitrary code or ambient-state reads.

### Path completion and Ritual quiescence

An empty selected edge set closes **one** path. The scheduler may declare the Ritual's continuation finished only when its reachable frontier is closed: every selected successor obligation has been discharged or explicitly terminalized, no eligible/running work or pending control decision remains, and every required join has a decided outcome. An unselected alternative is not live; a selected branch that is queued, running, awaiting a known retry, or waiting on a required predecessor is live. Missing worker observation or an unresolved dispatch lease is not proof of completion: it is pending/ambiguous and requires recovery or explicit attention. The final graph outcome is a separate reduction over recorded path outcomes, so an unhandled failure or exhausted loop cannot be converted into success merely because all paths have stopped.

Parallel branches that reconverge need a barrier over their declared incoming obligations, not a special winner-selection join. Required ordinary `from` inputs are valid only from `resolved` producer Activations, whose successful output contract guarantees the declared slots are populated. The receiver may run once every required routed predecessor has resolved and its declared bindings compose; a failed predecessor cannot be represented as a missing successful slot. A mapped fan-out can use an authored Gather/population projection; different predecessor Summons can bind distinct named slots to distinct targets; one receiver can use both. A selection or merge Summon decides what to do with those inputs through its normal command and output contract. The engine never supplies an implicit all-predecessor manifest or arrival-order winner. Alternative routes that select only a subset of a receiver's bound sources remain a separate authoring problem: the V1 AND-join would skip that receiver, and a later explicit population or optional-input contract would be needed to run it with the subset. The immediate semantic problem is proving the required incoming frontier closed for the right loop visit/cohort and replaying it after interruption.

### Fractional terminal outcomes

The Ritual's aggregate result should preserve partial success rather than collapse parallel paths into one Boolean. Count distinct **realized terminal occurrences**, not static terminal-node definitions or raw physical Wakings. If a terminal Summon is reached on several loop visits, each visit contributes its own occurrence; an unselected terminal node contributes none. A retry's multiple Wakings contribute only one semantic occurrence, while exact reuse may satisfy one without a new Waking. A path that closes early at a failure, input conflict, exhaustion, or explicit attention outcome also needs a counted terminal occurrence even though no terminal Summon Waking succeeded. The occurrence is anchored by its Activation/control-decision/visit identity, so duplicate notifications or replay do not inflate the denominator.

For a closed frontier let `N = S + F + A`, where `S` is known successful terminal occurrences, `F` is known failed/exhausted terminal occurrences, and `A` is terminal occurrences **explicitly** terminalized for attention after an ambiguous physical outcome or effect. Report `S/N` alongside all three counts, for example: “Ritual partially succeeded: 3 successes, 1 failure, and 1 ambiguous outcome among 5 terminal occurrences.” This is an outcome vector with a convenient fraction, not a claim that every physical attempt succeeded. **An unreconciled ambiguous attempt does not automatically become `A` or close its path.** Until an explicit attention decision terminalizes it, or while other selected branches are still running, the frontier is open: report a **provisional snapshot** and pending count, not a final fraction. A later authoritative reconciliation may change the derived summary without rewriting earlier facts.

The denominator equals `n + k` only when `n` means terminal occurrences actually reached on the first traversal and `k` the additional occurrences reached on later visits. The count of terminal Summon *definitions* is not enough: predicates may suppress a branch, one match may fan out to several, and an early failure may end a path before its intended leaf. The status contract must also decide whether a terminal occurrence representing a tolerated side-effect failure contributes to `F` or a separate category; it must not silently count as `S`.

## Durable control decision and recovery

A new authoritative control-decision fact should bind: the pinned graph/region, the current continuation and source Activation or invocation/loop fact, the terminal disposition and governing WakingResult when used, the exact named semantic values/field paths evaluated, every matched routing rule (or the unmatched fallback), the complete selected successor-edge set, and current visit number. The empty set records path end, not necessarily graph completion. Each selected edge has a durable successor obligation with its own identity and exact declared input bindings. A recurrence obligation additionally fixes the carried value references produced by its declared predecessor Summons; it does not choose among them. A successor Activation's cause must refer to its obligation and the decision. Decision identity is historical, not a content hash of the choice; identical choices in different visits are different facts.

The decision is the durable scheduling boundary. Record its full edge set and obligations before dispatching any of them or authorizing a next visit. On resume, reconstruct every still-pending obligation from the recorded decision and do not re-evaluate an already decided predicate against ambient files. A crash before the decision may safely re-evaluate the same immutable resolution under the pinned definition; a crash after it must replay the recorded choice and per-edge inputs. Atomic or idempotent decision/obligation creation must prevent replay from minting an unintended second Activation or visit. Local executors receive scoped obligations and return observations; they do not select routes. A bounded local pool executes independent ready obligations concurrently while routing and durable admission remain coordinated. A later remote executor can use the same obligation identity and fact-admission boundary, but its transport, authentication, claims/leases, and acknowledgement rules belong to a later distributed-execution slice. A Waking already authorized when its executor disappears retains the existing ambiguous-outcome rules; an obligation is not proof that its effect did or did not occur. An independent continuation can still make a rival claim; compatible history retains both, and the derived frontier must expose divergence rather than pick a winner by time or insertion order. The first implementation plan must specify the local atomic decision/obligation transaction and replay behavior, not a hypothetical remote lease protocol.

The `--why` chain for a revenant Activation should lead through its control decision, matching predicate rules, prior visit, budget position, and carried value identities to the prior resolution. Exhaustion should explain which decision requested another visit and which ceiling prevented it. Timestamps remain advisory chronology, not causal order.

## Static validity rules for the first slice

Validation should reject a region unless:

1. Its entry and back-edge source are declared, reachable, and in one acyclic body after the designated back edge is removed.
2. Every carried slot has one type-compatible seed and one type-compatible back-edge source, and every consumer reads the slot or another explicitly named value source. Invocation and engine-produced slots obey the same type-checking rules.
3. Every routing rule names observations available under its disposition: a JSON result field requires an authoritative resolution; exit code and signal require the matching known attempt outcome; `input_conflicted` has no Waking. Rules select only declared edges, and failure dispositions retain their failure meaning even when the path ends without a recovery successor. Duplicate edge selections have identical type-compatible bindings or are rejected. Each selected edge's value bindings must be available on its matching rule. The implicit unmatched case ends the path; it never implies approval.
4. The visit ceiling is positive and below the implementation maximum; exhaustion has a declared terminal disposition/continuation.
5. No ordinary dependency crosses backward between visits, no other entry enters the region body, and no path can re-enter the region except its declared back edge.
6. Every reachable cycle in the *control* graph contains this bounded back edge. The artifact dependency graph remains acyclic.

The first implementation should run these checks on the same normalized/elaborated definition execution uses. A later M8 structural verifier can extend the checks to nested recurrence, exit reachability, and worst-case work bounds without maintaining a second graph model.

## Alternatives considered

| Shape | Benefit | Cost / reason to defer |
| --- | --- | --- |
| Ordinary cyclic producer dependencies | Smallest apparent syntax change | Makes an input such as `review.plan` ambiguous across visits and breaks the existing DAG validation and one-pass scheduler. It needs hidden predecessor-selection rules. |
| Unroll a fixed number of rounds into distinct Summons | Can run on today's DAG machinery | The definition grows with the budget, changing the graph and its identity when a budget changes; it obscures the single repeated semantic operation and is poor for reusable Rituals. |
| External host loop invoking one-round Rituals | Already possible as orchestration | The loop decision and predecessor chain are outside GIWRI's authoritative execution history. Useful interim dogfood, insufficient for a proper recurrent Ritual. |
| Structured region with seed/carry slots | Makes predecessor values, budget, and re-entry explicit; keeps the body DAG analyzable | Its dedicated region declaration is superseded by graph-inferred recurrence with budget/carry on the entry Summon. |

## First implementation slice and acceptance evidence

Design the generic value contracts, control record, and authoring schema together, then build the smallest end-to-end specimen with deterministic local payloads: typed invocation seed -> scheduler evaluates route -> ordinary Summon revises value -> recurrence -> stop. Test an invocation enum routing to one of two declared branches, an integer visit value delivered to a Summon, a selector Summon choosing a value for a later Summon, first-visit stop, several visits, success on the final allowed visit, and exhaustion when another visit is requested. Include one decision that dispatches two **concurrently executing local successors**, a join over both into an ordinary selector/merger Summon, and interruption after decision recording but before both obligations are dispatched. Test bounded admission and different completion orders without changing the recorded edge set. Test no-match path end while a sibling remains live, explicit `otherwise`, two independent rules matching at once, and conflicting bindings to one selected edge. Permuting rule declarations, fact arrival, and worker completion order must preserve the selected set and final causal outcome. Branch fixtures must cover exit zero with contract failure, a selected nonzero code, a different nonzero code, signal termination, timeout, known sandbox non-launch, named JSON object fields with valid/invalid/missing values, failure after a retry, exact substitution of a semantic result, and an ambiguous Waking with no result that cannot masquerade as a crash branch. Test duplicate and late completion notifications, interruption on both sides of the control-decision record, and a worker that never reports after dispatch. Verify `resume`, `why`, and identity-compatible history union for the new fact family. The plan-review Ritual can then replace the deterministic payloads once its typed round candidate and trusted finalization path are ready.

## Settled first-slice scope

- One local coordinator in the invoking process dispatches to a bounded local executor pool. Independent selected branches actually run concurrently; remote transport and leases are deferred.
- Exceeding `max_visits` closes the path as `exhausted`, with no authored recovery successor in this slice.
- An unreconciled ambiguous attempt leaves the frontier open. Reports show provisional counts until authoritative reconciliation or a separately designed explicit attention-terminalization operation.

## Specification closure for the proposed first slice

The four items below are answered in [bounded-recurrence-v1-contract.md](bounded-recurrence-v1-contract.md). They remain implementation and conformance tasks, not owner decisions silently left open.

1. **Cycle surface:** exact TOML shape, visit-scoped slot naming, and how the statically inferred cycle exposes carried values to downstream consumers. The approved contract resolves this without an authored region.
2. **Control fact protocol:** exact record family, per-edge successor-obligation identity, local transaction boundary, replay, join eligibility, and treatment of concurrent sibling continuations. Remote dispatch claims/leases are explicitly outside the first slice. This is the main crash/recovery design risk.
3. **Generic value contract:** the constraint vocabulary and adapters in `typed-value-flow-design.md`, including invocation argument identity, integer loop values, required named JSON fields, and author-declared bindings from mapped or heterogeneous predecessors into ordinary selector/merger Summons.
4. **Graph outcome and joins:** the required-predecessor join's closed-frontier proof and visit/cohort identity, exact terminal-occurrence identity, and how tolerated failures appear in the outcome vector. Optional alternative-reconvergence inputs and explicit attention terminalization are separate features if a concrete Ritual requires them. These must distinguish an ended path from a successfully completed Ritual.

Plan-review finalization—how a trusted component attaches review/plan provenance and produces the next immutable history tree—is later workflow integration, not a blocker for the generic recurrence specimen.

## Sources reconciled

- `docs/control-execution-semantics.md`: retry/revenance, immutable dataflow, producer policy, acyclic artifact causality.
- `docs/causal-history-and-convergence-semantics.md`: explicit causal relations and compatible fact union.
- `docs/state-transition-and-dataflow-semantics.md`: fresh input resolution on revenance and boundary effect distinctions.
- `docs/semantic-value-and-slot-model.md`: proposed JSON semantic slot and typed result envelope.
- `docs/typed-value-flow-design.md`: proposed extension of slot and input-binding semantics to invocation, loop, and joined predecessor sources.
- `agent-plans/2026-08-29-plan-review-process-plan.md`: convergence, tentative ten-round budget, immutable round history, and explicit project-state carry.
- `docs/workflow-tooling-failure-matrix-research.md` and `docs/static-analysis-and-workflow-verification.md`: comparative failure modes and loop soundness obligations.
