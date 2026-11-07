# Plan: consumer-declared admission (pull-based control)

**Date:** 2026-11-07
**Status:** Proposed design. Not reviewed. Implementation is **not authorized**.
**Scope:** Replace GIWRI's producer-routed (push) control model with consumer-declared admission (pull). A Summon declares its outputs, its inputs, and the conditions under which it runs. The scheduler computes the execution graph from those declarations.
**Supersedes, once approved:**
- producer-side `route` and `policy`;
- the producer-owned `RouteDecision` admission model;
- the binding-derived join rule (`docs/bounded-recurrence-v1-contract.md:117`).

**Rebases:** `agent-plans/2026-10-10-recurrence-input-dataflow-redesign.md`. Its §6.3 admission, scope, and exhaustion rules are restated here on pull control (§8).

## 1. Decision

> **A Summon never names its consumers.** It records facts: artifacts in the CAS, and one terminal disposition with its detail. Every Summon declares what it needs (`input`, `stdin`, `evidence-from`) and when it runs (`when`). Whether a Summon runs is a deterministic function of recorded facts.

The owner decided this on 2026-11-07, after comparing push and pull directly.

**Provenance.**
- The comparative research adopted Bazel/Nix-style declared inputs for data (`docs/workflow-tooling-failure-matrix-research.md:94-129`, "ADAPT").
- The control layer was nevertheless built push-based (`docs/typed-value-flow-design.md:65`).
- Three reviews of the recurrence plan (2026-11-07) traced most of their defects to that mismatch: a binding was both a pull data requirement and a push-routed edge. That produced:
  - circular edge derivation;
  - bindings that could never be satisfied because no route selected them;
  - provenance stranded on edge obligations;
  - `after` boilerplate.

**Why pull fits GIWRI.**
- **Uniform causality.** Data and control share one causal model: every admission and every input resolves against recorded immutable facts.
- **Idempotent admission.** Admission is a pure function of facts. Any coordinator computes the same answer, so admission is idempotent by key and needs no producer-side decision about successors. That matches the preference for decentralized operation and idempotent merge.
- **Locality.** Adding a repair Summon, a tracker, or a second reviewer never edits the producer. Fan-out and parallel paths fall out of the dependency graph.

**What push did better, kept by guardrails (§7).**
- A choice written in one table, readably exclusive and complete.
- Immediate knowledge that nothing handles an outcome.
- "What runs after B" readable at B.

## 2. Examples first

### 2.1 Repair on a missing artifact

```toml
[ritual.summon.a]
command = ["scripts/gather-context"]
binding = [{ kind = "create", path = "/out/" }]
slots.context = { path = "/out/context", kind = "tree" }

[ritual.summon.b]
command = ["scripts/build"]
input = [{ from = "a.context", target = "/in/context", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.file = { path = "/out/file.json", kind = "file" }
# No route and no policy: B records `file` (or not) and one disposition.

[ritual.summon.d]
command = ["scripts/use"]
input = [{ from = "b.file", target = "/in/file.json", access = "read" }]
# No `when`: D runs once every `from` input has resolved.

[ritual.summon.c]
command = ["scripts/repair"]
when = { source = "b", disposition = "contract_failed", detail = { code = "missing_slot", slot = "file" } }
input = [
  { from = "a.context", target = "/in/context", access = "read" },
  { evidence-from = "b.file", target = "/in/b-failure", access = "read" },
]
```

- **D** runs when `b.file` exists. **C** runs when B finished without it. Neither is named by B.
- **`a.context` in C** resolves to the A Activation that B consumed. That is the nearest A in the causal history of C's triggering fact (§5.2), never "the latest A".
- **Unhandled failures are diagnosed.** If B fails with `execution_failed` and nothing declares a `when` for that outcome, the path ends in a recorded terminal outcome (§6). Its message names the gap: *"`b` ended `execution_failed`. `d` required `b.file`. No Summon handles this outcome."*

### 2.2 The review loop

```toml
[ritual.summon.prepare]
command = ["scripts/select-plan"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }

[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
# `initial` is occurrence 1's dependency (the lead-in); `previous` is
# occurrence n>1's dependency (the back edge). No other control is declared.
state.plan = { kind = "tree", initial = "prepare.plan", previous = "fold.plan" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "file" }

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

[ritual.summon.fold]
command = ["scripts/fold"]
when = { output = "decide.assessment.verdict", eq = "revise" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }

[ritual.summon.report]
command = ["scripts/report"]
when = { any = [
  { output = "decide.assessment.verdict", eq = "done" },
  { exhausted = "review" },
] }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

How control works here:
- The **dependency graph** is computed from every `from`, `evidence-from`, `when` source, `initial`, and `previous`.
- `previous = "fold.plan"` closes the cycle `review → … → fold → review`. `review` carries `max_visits`, so it is the loop entry, and `fold → review` is the back edge.
- **`fold` and `report`** both read `decide`'s verdict. The exclusivity guardrail (§7.1) proves their triggers are disjoint, so one occurrence either continues or exits, never both.
- **Exhaustion.** `{ exhausted = "review" }` is the fact recorded when `fold` resolves on the last allowed occurrence: the back-edge dependency is requested but cannot be admitted. `report` handles it, so the exhaustion is routed and not terminal.
- **No `route`, `policy`, or `after` anywhere.**

### 2.3 The feature loop (nested)

The owner's design-and-implement loop is in the recurrence plan §6.5, written push-style. In pull form, its control reduces to these declarations:

| Summon | Declared control |
| --- | --- |
| `prep` | Outer loop entry. `state.feedback = { initial = "invocation.brief", previous = "review.feedback" }`. |
| `plan` | Inner loop entry. `state.draft = { initial = "prep.brief", previous = "plan.draft" }` and `when = { output = "plan.verdict.next", eq = "revise", self = true }` for n>1. |
| `implement` | Inner loop entry. `state.work = { initial = "project.capture", previous = "implement.work" }`. `when` for occurrence 1: `{ any = [{ output = "plan.verdict.next", eq = "ready" }, { exhausted = "plan" }] }`; for n>1: `{ output = "implement.status.tests", eq = "fail", self = true }`. |
| `review` | `when = { any = [{ output = "implement.status.tests", eq = "pass" }, { exhausted = "implement" }] }`. It reads `plan.draft` and `implement.work` as ordinary inputs. |
| `deliver` | `when = { output = "review.decision.next", eq = "accept" }`. |
| `escalate` | `when = { exhausted = "prep" }`. |

`review` reads both loops' artifacts with plain `from` bindings. Its trigger is a fact of the exiting `implement` occurrence. `plan.draft` resolves to the nearest `plan` Activation in that trigger's causal history: the planning occurrence that said `ready`, or the one that exhausted.

**Why the guardrail is not optional.** Without its `when`, `review` would trigger on every `implement` occurrence, because `implement.work` resolves on every attempt. The guardrail refuses that (§7.1) with a located message: *"`review` consumes `implement.work`, which resolves on every `implement` occurrence. Declare a `when` that excludes continuation."*

**Open (§11 Q2).** The occurrence-1 versus n>1 `when` split and the `self` marker shown above are a strawman. The cleanest spelling of per-ordinal triggers on a loop entry is still open.

## 3. Facts a Summon records

A settled Activation records two kinds of fact:
- the **artifacts** it resolved into the CAS, one per declared slot that it produced and validated;
- exactly one **disposition** (`resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, `skipped`, `publish_ambiguous`), with its **detail**: exit code, signal, or missing-slot evidence.

The scheduler also records **loop facts**: a `LoopVisit` per occurrence, and an **exhaustion** fact when an occurrence's back-edge dependency is requested beyond the budget.

Facts are immutable. A Summon writes nothing about successors.

## 4. Authored surface

1. **Data requirements** (unchanged spelling):
   - `input` with `from`;
   - `stdin`;
   - `evidence-from`, which is retained failure evidence, valid only against `execution_failed` and `contract_failed`.

   A `from` requirement is satisfiable only by a resolved artifact.
2. **`when`** is the admission condition, a predicate over facts:
   - `{ output = "<producer>.<slot>.<field…>", <comparison> }` — over a resolved json artifact; it implies the artifact is required;
   - `{ source = "<producer>", disposition = "…", detail = {…} }` — over a disposition;
   - `{ source = "<producer>", attempt = … }` — over the attempt count, with today's restrictions;
   - `{ exhausted = "<loop entry>" }` — over an exhaustion fact;
   - `{ all = [...] }` — conjunction;
   - `{ any = [...] }` — **alternatives over one anchor only**. Every alternative must be a fact of the same producer Activation or the same loop occurrence, so the alternatives are mutually exclusive outcomes of one event. A cross-producer `any` is refused: it is the deferred alternative-subset join.
3. **Default `when`.** With no `when`, a Summon runs when every `from`/`stdin` requirement has resolved. That is exactly today's default-policy behaviour for an acyclic graph.
4. **Ordering-only dependency.** Today's `after = ["x"]` becomes sugar for `when = { source = "x", disposition = "resolved" }`.
5. **Removed:**
   - `route`, `policy`, and `RouteRule` targets;
   - the `RouteTargetHasNoDerivedEdge` and "routed only on `resolved`" checks, which become satisfiability checks (§7.3).
6. **Unchanged:**
   - `state`, `iteration`, `max_visits`, the three-component references, and reserved names (recurrence plan §6.3 rules 8–10);
   - slots and shapes;
   - Capture and Publish boundaries.

## 5. Computed topology and admission

### 5.1 Static topology

- **Dependency graph.** One edge `P → C` for every fact source `P` named by `C`: `from`, `stdin`, `evidence-from`, `when` sources, `initial`, and `previous`.
- **One graph for everything.** It is the only graph. Loop inference (recurrence plan §6.3 rule 1: proper loop forest, one entry, one back edge) runs on it. No edge depends on the inferred loops, so the derivation is not circular.
- **Back edges and lead-ins.** A loop entry's back-edge dependency is its `previous` source, or a self-referencing `when`. Its lead-in dependencies are its `initial` source and its other outside requirements.

### 5.2 Admission

A Summon `C` is admitted in scope `S` when:

1. **Its `when` holds** on final facts in `S`. "Final" means the facts' Activations have settled.
2. **Every `from` requirement resolves.**

The **anchor** of an admission is the set of facts that satisfied `when`. With the default `when`, the anchor is the resolved required artifacts.

**Input resolution.** Every input of `C` resolves to the nearest Activation of its producer in the anchor's causal history. The causal history is the chain of recorded admission anchors. If there is no such Activation, the requirement is unsatisfied (§6).

The selected facts are pinned in `ResolvedInputSet` at authorization, as today. No input value is carried on an edge record.

**Joins.** A Summon whose anchor spans several producers is an AND-join. Its anchor facts must share one scope occurrence and one **cohort**, meaning the most recent fact all their histories have in common. That is today's structured-fork rule restated, with the cohort found from history instead of from a producer's route decision.

**Unproven joins.** A join whose cohort cannot be proven unique statically is refused. Cross-cohort and alternative-subset joins remain deferred.

**Loops.** Admission by ordinal, path-scoped occurrence identity, and per-parent-occurrence restart (recurrence plan §6.3 rule 2 and §6.5) apply unchanged:
- **Occurrence 1.** The loop entry's occurrence 1 is anchored on its lead-in facts.
- **Occurrence n>1.** It is anchored on the back-edge fact from occurrence n−1.
- **Exhaustion.** When that back-edge fact appears on the final allowed occurrence, the scheduler records an exhaustion fact instead of admitting occurrence n+1.

**Scope of a consumer.** A consumer anchored on a loop member's facts, but outside that loop, is scoped to the exiting occurrence's path. A side branch therefore keeps its own occurrence identity, which fixes the recurrence plan's third-review finding M2.

### 5.3 Records

Producer-owned `RouteDecision` is replaced by a consumer-owned **`AdmissionDecision`**:
- **Key:** `(continuation, consumer, scope occurrence, unordered anchor fact IDs)`.
- **Body:** the matched `when` predicate, or the default.
- **Admission:** it is admitted once per key, in the same transaction that creates the Activation and, where relevant, the `LoopVisit`.

A same-key claim with a different body is a divergent claim, handled as today.

**`EdgeObligation`.** It is reduced to a projection of `AdmissionDecision` anchors, or removed. §11 decides which.

**`JoinDecision`.** It becomes an `AdmissionDecision` whose anchor spans several producers.

**`TerminalOccurrence`.** It is derived per §6.

## 6. Unclaimed facts, quiescence, and terminal outcomes

**Claims.** A settled Activation's facts are **claimed** in scope `S` when some `AdmissionDecision` in `S` anchors on them.

**Potential claimants.** These are known statically: the Summons whose `when` or default requirements name this producer.

**Final.** A fact is final-unclaimed in `S` once every potential claimant is impossible in `S`. A claimant is impossible when:
- its `when` is false on final facts;
- a required artifact is final-absent;
- or its other anchors can no longer arise.

"Can no longer arise" is decided per scope from the static topology and the settled set: no Activation that could produce the missing fact remains unsettled or admissible in `S`. This closes the recurrence plan's third-review finding D1.

**Terminal outcomes.**
- A resolved Activation whose facts end final-unclaimed is a `success` leaf.
- A failure disposition that ends final-unclaimed is a `failure` leaf.
- An exhaustion fact that ends final-unclaimed is an `exhausted` leaf.
- A claimant that was impossible only because an artifact it required is absent records an **inferred unsatisfied-input outcome**. It names the consumer, the missing artifact, the producer occurrence, and that producer's disposition. That outcome is the owner's "useful error message".

Outcome counting otherwise follows the contract (`bounded-recurrence-v1-contract.md:160`):
- a failure claimed by a repair Summon is not terminal;
- a handled exhaustion is not terminal;
- joined paths count once.

## 7. Guardrails

### 7.1 Choices are data, checked statically

For every producer `P`, validation collects every `when` predicate over `P`'s facts. For an enum output, that includes every `eq` value. Validation checks two properties.

**Exclusivity, required where it matters:**
- **Inside a loop.** A trigger that continues the loop, meaning one on the back-edge path, and a trigger that exits the loop's continuation path must be provably disjoint.
- **Provably disjoint means one of:**
  - distinct `eq` constants on the same path;
  - distinct dispositions;
  - an `exhausted` fact versus any ordinary outcome.
- **A loop member's output read from outside its loop** must be read under a `when` that is exclusive with continuation. Otherwise the consumer would trigger on every occurrence.
- Each of these is a located refusal.

**Coverage, reported but not refused:**
- `giwri check` lists every outcome no `when` claims. Examples are an enum value, or a failure disposition of a Summon whose consumers all require its artifacts.
- These end in default terminal outcomes at runtime (§6).

### 7.2 Computed-graph view

`giwri graph` (or `why --successors`) renders, from the computed topology:
- the dependency graph;
- for each producer, every claimant grouped by outcome.

That recovers "what runs after `b`" without the author writing successor lists. `why` for an Activation names its `AdmissionDecision`, the matched predicate, and its anchor facts.

### 7.3 Satisfiability

- **No impossible requirements.** Every `from` requirement must be satisfiable on some path. Its producer must be able to resolve that slot in a context that can anchor the consumer.
- **No dead Summons.** Every `when` must be satisfiable by some combination of declared dispositions and shapes.
- **`evidence-from` stays restricted.** It is valid only against the failure dispositions that carry evidence (`docs/authored-surface-schema.md:369`).

These replace the push-era route-compatibility checks.

## 8. What this removes from the recurrence plan

The recurrence plan's third review found 16 defects. Pull control removes or reshapes most of them:
- **Rule 4 circularity (M1):** removed. One dependency graph, with no classification by loop.
- **Value references:** removed. Every binding is a requirement, and control comes from `when`.
- **Single continuation token (M3):** restated as the §7.1 exclusivity guardrail on continuation versus exit triggers, checked on the predicates themselves.
- **"Unique" ancestry (M4):** replaced by nearest-in-anchor-history resolution (§5.2), with selections pinned in `ResolvedInputSet`.
- **Exhaustion versus the `RouteDecision` record (D3):** removed. Exhaustion is a fact, and its handler is an ordinary `when`.
- **Lead-in join model (D2):** an `AdmissionDecision` anchored on lead-in facts.
- **Nested ordinal-1 cause (D4):** the `AdmissionDecision` is the recorded cause.
- **Provenance off obligations (D5):** `ResolvedInputSet` and the `AdmissionDecision` anchor.
- **Side-branch scope (M2):** §5.2 scope rule.
- **Quiescence (D1):** §6.

The recurrence plan keeps:
- its state and iteration surface (§3, §6.1, §6.3 rules 8–10);
- path identity (§6.5 table, re-keyed on `AdmissionDecision`);
- loop-forest inference (rule 1);
- admission by ordinal (rule 2, restated on anchors);
- budgets and ceilings (rule 11).

Its rules 3, 4, 7, and 12 and its specimens are rewritten in pull form once this plan is approved.

## 9. Migration

There is no public release, and the parser is latest-only by owner decision, so there is no compatibility layer.

- **Grammar.** Remove `route` and `policy`, and add `when`. `after` stays as sugar. Bump the authored schema version.
- **Ritual crate.** Replace `derive_edges` and `effective_policies` with dependency-graph construction. Move route-rule predicate parsing to `when`. Replace `check_route_edges` and `check_structured_joins` with §5.2 and §7 checks.
- **Engine.** Replace producer-side route evaluation with consumer-side admission evaluation over settled facts:
  - add the `AdmissionDecision` record and transaction;
  - re-key recovery;
  - rework or remove `EdgeObligation` (§11).
- **Command line.** Change `why`, `report`, and `resume` to render admissions and anchors, and add the computed-graph view.
- **Docs.** Supersede `docs/typed-value-flow-design.md`'s scheduler-decision section and the contract's route, join, and obligation paragraphs. Update `docs/authored-surface-schema.md`.
- **Examples and fixtures.** Migrate every Ritual, the landed recurrence and exhaustion tests, and the bounded-review example.
- **Ordering.** This plan lands first. The recurrence redesign follows on top of it.

## 10. Reference fixtures (before implementation)

1. **Repair on a missing artifact** (§2.1). Cover three cases:
   - D on success;
   - C on `contract_failed` with missing `file`, receiving the exact A that B consumed;
   - the unhandled-`execution_failed` terminal outcome and its message.
2. **Acyclic parity.** Existing acyclic fixtures, migrated with no `when`, admit exactly the same Activations as today.
3. **Fan-out without enumeration.** Three consumers of one artifact run in parallel; the producer declares nothing.
4. **Join cohort.** A structured fork-join resolves to one cohort. A cross-cohort join is refused.
5. **Review loop** (§2.2). Cover continuation versus exit exclusivity, handled exhaustion to `report`, and the refusal when `report`'s `when` is removed.
6. **Feature loop** (recurrence plan §6.5, in pull form). Cover nested restart and value resolution to the exiting occurrence.
7. **Quiescence.** A claimant made impossible late, after a slow unrelated branch settles, produces its terminal outcome only then, never earlier.
8. **Crash and resume.** Cover each point: before an `AdmissionDecision`, after it, and mid-join. Each yields identical admissions without re-evaluation.
9. **Guardrail diagnostics.** Each §7 refusal and coverage report is located and names the facts involved.

For every fixture, assert `AdmissionDecision` anchors, `ResolvedInputSet` identities, `LoopVisit` paths, terminal outcomes, and `why` output. Vary completion order and assert identical results.

## 11. Open questions

1. **`EdgeObligation`.** Keep it as a projection of anchors, useful for `report`'s live frontier, or remove it and derive the frontier from admissible-but-unadmitted Summons?
2. **Loop-entry trigger spelling.** A loop entry has different occurrence-1 and n>1 conditions. Should the n>1 condition always come from `previous`, or a self-referencing `when`, and what is the cleanest spelling of a stateless retry's back-edge trigger?
3. **`any` scope.** Is "alternatives over one anchor" enough for real Rituals, or is a bounded cross-producer `any` needed soon?
4. **Coverage strictness.** Should uncovered enum values in a loop's decision be refused rather than reported?
5. **Publish.** Publish effects and ambiguity (`publish_ambiguous`) under consumer-declared admission: confirm that nothing about effect attempts depends on producer routing.

## 12. Non-goals

- Cross-producer alternatives (alternative-subset joins), cross-cohort joins, and parallel sibling loops.
- An expression language in `when` beyond today's route predicates.
- Dynamic graph expansion or runtime-discovered Summons. The topology is static and computed at validation.
- Compatibility with push-era authored Rituals.

## 13. Review protocol

Write §10 fixtures 1, 2, and 5 in this syntax. Give them, without this plan, to a reviewer unfamiliar with the implementation, and ask them to say what runs, in what order, and why. Then run a blind code-grounded review of §§4–7, verifying them against the landed scheduler, records, and contract. Per the fold rule, re-review every fold.
