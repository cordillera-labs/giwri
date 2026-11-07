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

`decide` is a **gate**: a Summon whose job is to answer a question. Its answers are declared outcomes (§4.2).

```toml
[ritual.summon.prepare]
command = ["scripts/select-plan"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }

[ritual.summon.review]
command = ["scripts/review"]
# The loop's continuation is declared once, with its budget (§4.4).
max_visits = { from = "invocation.max_rounds", again = { source = "decide", outcome = "revise" } }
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

[ritual.summon.decide]                 # gate: "is the plan done?"
command = ["scripts/decide"]
input = [
  { from = "summarize.summary", target = "/in/summary.json", access = "read" },
  { from = "check.findings", target = "/in/findings.json", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
  { from = "review.iteration.max_visits", env = "MAX_ROUNDS" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.assessment = { path = "/out/assessment.json", kind = "json", shape = { type = "object", fields = { verdict = { type = "enum", values = ["revise", "done"] } } } }
outcomes.revise = { output = "assessment.verdict", eq = "revise" }
outcomes.done = { output = "assessment.verdict", eq = "done" }

[ritual.summon.fold]
command = ["scripts/fold"]
when = { source = "decide", outcome = "revise" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }

[ritual.summon.report]
command = ["scripts/report"]
when = { any = [{ source = "decide", outcome = "done" }, { exhausted = "review" }] }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

How control works here:
- **Occurrence 1** of `review` triggers on its frontier requirement `prepare.plan` (§5.2).
- **Occurrence n>1** requires `again` (`decide: revise`) and `previous` (`fold.plan`).
  - `fold` is downstream of `decide`, so the frontier is `fold.plan`.
  - `review` n+1 therefore waits for the folded plan, and `decide`'s outcome is checked in that plan's history.
- **Gates.** `fold`, `report`, and the loop's `again` all key on `decide`'s outcomes. Outcomes are exclusive by construction, so one occurrence either continues or exits, never both.
- **Exhaustion.** It is recorded when `again` holds on the final allowed occurrence, and `report` claims it.
- **No `route`, `policy`, or `after` anywhere.**

### 2.3 The feature loop, with real gates

This is the owner's design-and-implement loop. Planning and implementation each loop until a gate says they are done. Implementation passes through three parallel deterministic test gates, AND-joined in a fail-fast concurrency group. An agent then splits the change into reviewable groups, which fan out to one review agent each. A deterministic gate tallies the gathered reviews. The outer loop restarts at `prep` when the final review asks for another feature round.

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

# ── Outer loop: one feature round per occurrence ─────────────────────
[ritual.summon.prep]
command = ["scripts/prep"]
max_visits = { from = "invocation.feature_rounds", again = { source = "review", outcome = "revise" } }
state.feedback = { kind = "json", shape = { type = "string", max_bytes = 4096 }, initial = "invocation.brief", previous = "review.feedback" }
input = [
  { from = "prep.state.feedback", target = "/in/feedback.json", access = "read" },
  { from = "prep.iteration.number", env = "FEATURE_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.brief = { path = "/out/brief", kind = "tree" }

# ── Planning loop ────────────────────────────────────────────────────
[ritual.summon.plan]
command = ["scripts/plan"]
max_visits = { from = "invocation.plan_rounds", again = { source = "plan_check", outcome = "revise" } }
state.draft = { kind = "tree", initial = "prep.brief", previous = "plan.draft" }
input = [
  { from = "plan.state.draft", target = "/in/draft", access = "read" },
  { from = "plan.iteration.number", env = "PLAN_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.draft = { path = "/out/draft", kind = "tree" }

[ritual.summon.plan_check]             # agent gate: "is the plan ready?"
command = ["agents/plan-check"]
input = [{ from = "plan.draft", target = "/in/draft", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.verdict = { path = "/out/verdict.json", kind = "json", shape = { type = "object", fields = { ready = { type = "boolean" } } } }
outcomes.ready = { output = "verdict.ready", eq = true }
outcomes.revise = { output = "verdict.ready", eq = false }

# ── Implementation loop: parallel test gates, then a review fan-out ──
[ritual.summon.implement]
command = ["agents/implement"]
# Occurrence 1: planning said ready, or planning ran out of rounds (best draft so far).
when = { any = [{ source = "plan_check", outcome = "ready" }, { exhausted = "plan" }] }
# Occurrence n>1, either:
#  - some test shard failed (evaluated once, when both shards have settled), or
#  - the code reviews requested changes.
# Exclusive along one gate chain: `split`, and so `tally`, requires both shards to pass (§4.3).
max_visits = { from = "invocation.impl_rounds", again = { any = [
  { any = [{ source = "unit_tests", outcome = "fail" }, { source = "integration_tests", outcome = "fail" }, { source = "e2e_tests", outcome = "fail" }] },
  { source = "tally", outcome = "changes" },
] } }
state.work = { kind = "tree", initial = "project.capture", previous = "implement.work" }
input = [
  { from = "implement.state.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
  { from = "implement.iteration.number", env = "ATTEMPT" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }

# Two parallel deterministic gates. Both trigger on `implement.work`; neither names the other.
[ritual.summon.unit_tests]
command = ["scripts/test", "--suite", "unit"]
input = [{ from = "implement.work", target = "/in/work", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report.txt", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }           # a failing suite is an answer, not an execution failure

[ritual.summon.integration_tests]
command = ["scripts/test", "--suite", "integration"]
input = [{ from = "implement.work", target = "/in/work", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report.txt", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }

[ritual.summon.e2e_tests]              # expensive
command = ["scripts/test", "--suite", "e2e"]
input = [{ from = "implement.work", target = "/in/work", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report.txt", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }

# Fail fast: the first shard to answer `fail` (or to fail execution) stops the
# rest, so a broken unit suite never pays for a full e2e run. Stopped shards
# settle `cancelled` (§4.7). The review fan-out below declares no group, so
# every review runs to completion.
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]
fail-fast = { stop-on = ["fail", "execution_failed", "contract_failed"] }

# AND-join of the parallel gates. An agent splits the change into reviewable groups.
[ritual.summon.split]
command = ["agents/split-for-review"]
when = { all = [{ source = "unit_tests", outcome = "pass" }, { source = "integration_tests", outcome = "pass" }, { source = "e2e_tests", outcome = "pass" }] }
input = [
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.groups = { path = "/out/groups", kind = "collection" }

# Dynamic fan-out: one review agent per group (landed Expansion/Gather design).
[ritual.expansion.code_reviews]
template = "code_review"
collection = "split.groups"
key = "group_id"
item = { target = "/in/group.json", access = "read" }

[ritual.summon.code_review]            # agent gate, run once per group
command = ["agents/code-review"]
input = [{ from = "implement.work", target = "/in/work", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "json", shape = { type = "object", fields = { approve = { type = "boolean" } } } }
outcomes.approve = { output = "notes.approve", eq = true }
outcomes.changes = { output = "notes.approve", eq = false }

[ritual.gather.code_review_results]
expansion = "code_reviews"
member-slot = "notes"
member-outcome = true                  # new: project each member's declared outcome (§4.6)
slots.population = { kind = "collection" }

# The population decision is an ordinary gate over the Gather projection.
[ritual.summon.tally]                  # deterministic gate: "did every review approve?"
command = ["scripts/tally-reviews"]
input = [{ from = "code_review_results.population", target = "/in/reviews", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.approval = { path = "/out/approval.md", kind = "file" }
slots.requested = { path = "/out/requested.md", kind = "file" }
outcomes.approved = { exit = 0, slots = ["approval"] }
outcomes.changes = { exit = 1, slots = ["requested"] }

# ── Outer gate ───────────────────────────────────────────────────────
[ritual.summon.review]                 # agent gate: "is the feature acceptable?"
command = ["agents/review"]
# No `when`. The frontier requirement is `tally.approval`, which exists only
# under `tally: approved`. `implement.work` and `plan.draft` resolve through
# that trigger's history (§5.2).
input = [
  { from = "tally.approval", target = "/in/approval.md", access = "read" },
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
  { from = "prep.iteration.number", env = "FEATURE_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.decision = { path = "/out/decision.json", kind = "json", shape = { type = "object", fields = { accept = { type = "boolean" } } } }
slots.feedback = { path = "/out/feedback.json", kind = "json", shape = { type = "string", max_bytes = 4096 } }
outcomes.accept = { output = "decision.accept", eq = true }
outcomes.revise = { output = "decision.accept", eq = false, slots = ["feedback"] }

[ritual.summon.deliver]
command = ["scripts/deliver"]
when = { source = "review", outcome = "accept" }
input = [{ from = "implement.work", target = "/in/work", access = "read" }]

[ritual.summon.escalate]
command = ["scripts/escalate"]
when = { exhausted = "implement" }
input = [
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "unit_tests.report", target = "/in/tests.txt", access = "read" },
]
# An unhandled outer exhaustion (`prep` out of feature rounds) is an
# `exhausted` terminal outcome, with nothing declared for it.
```

What the gates buy:

| Question | Answered by | Who consumes the answer |
| --- | --- | --- |
| Is the plan ready? | `plan_check` (agent) | `plan`'s `again` (revise); `implement` occurrence 1 (ready) |
| Do the tests pass? | `unit_tests` ∥ `integration_tests` ∥ `e2e_tests` (deterministic, parallel, fail-fast group) | `implement`'s `again` (any fails); `split` (all pass, AND-join) |
| How should the change be reviewed? | `split` (agent; emits a collection, not a gate) | the `code_reviews` expansion, one member per group |
| Does this group look right? | `code_review` (agent, one per group) | `code_review_results` Gather, which projects member outcomes |
| Did every review approve? | `tally` (deterministic, over the Gather) | `implement`'s `again` (changes); `review`, implicitly, through `tally.approval` (approved) |
| Is the feature acceptable? | `review` (agent) | `prep`'s `again` (revise); `deliver` (accept) |

Things to notice:
- **Nobody routes.** Every Summon declares what it needs, and every decision is a gate's declared outcome.
- **`review` declares no `when` at all.** Its outcome-specific requirement, `tally.approval`, is the trigger.
- **Parallelism is never enumerated by a producer.** `implement` does not know its test gates exist, and `split` does not know how many reviewers will run. The test shards AND-join at `split`, and the dynamic reviews converge through the Gather.
- **Fail-fast is authored, not assumed.** The test shards stop each other; the review fan-out runs to completion, which is the default.
- **The gate-anchored loop rule (§7.1) holds.** Each loop's `again` is a gate outcome. Each consumer outside a loop is anchored on an outcome of that loop's gate chain that excludes `again`:
  - `implement` is anchored on `plan_check: ready`;
  - `review` on `tally: approved`;
  - `deliver` on `review: accept`;
  - `escalate` on exhaustion.
- **Failure context reaches `escalate`.** It reads `unit_tests.report` from the final attempt through history. Both `again` alternatives require both shards to have settled in that attempt, so the requirement always resolves.

## 3. Facts a Summon records

A settled Activation records:
- the **artifacts** it resolved into the CAS, one per declared slot that it produced and validated;
- exactly one **disposition**: `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, `skipped`, or `publish_ambiguous`, with its **detail**: exit code, signal, or missing-slot evidence;
- for a `resolved` Activation of a Summon that declares `outcomes`, exactly one **outcome** name (§4.2);
- a new disposition, **`cancelled`**, for a member of a fail-fast concurrency group that was stopped, or never started, because another member's result triggered the group's stop. Its detail names the group, the triggering Activation, and whether the member had started (§4.7).

The scheduler also records a **group stop** fact, naming the group occurrence and the triggering Activation.

The scheduler also records **loop facts**: a `LoopVisit` per occurrence, and an **exhaustion** fact when a loop's `again` holds on its final allowed occurrence.

Facts are immutable. A Summon writes nothing about successors.

## 4. Authored surface

### 4.1 Data requirements

The spelling is unchanged:
- `input` with `from`;
- `stdin`;
- `evidence-from`, which is retained failure evidence, valid only against `execution_failed` and `contract_failed`.

A `from` requirement is satisfiable only by a resolved artifact.

### 4.2 Declared outcomes

A gate answers a question. Today, a deterministic test runner that says "no" exits non-zero, which records `execution_failed` and conflates the answer with a crash. A Summon may instead declare its **outcomes**: named, mutually exclusive answers that are each a *successful* execution.

```toml
outcomes.pass = { exit = 0 }                                   # by exit status
outcomes.fail = { exit = [1] }
outcomes.complete = { output = "verdict.complete", eq = true, slots = ["approval"] }  # by output contract
```

**Selectors.**
- **`exit`:** an exit code or list of codes.
- **`output`:** a comparison on a declared json slot field, exactly the landed route-predicate comparison.

A Summon's selectors must all be of one kind and pairwise disjoint: distinct exit codes, or distinct constants on the same field. Validation proves disjointness, so outcomes are exclusive by construction. A Summon with outcomes has at least two.

**Outcome-specific slots.**
- A slot listed in an outcome's `slots` is required only under that outcome, and is absent under the others.
- A slot listed under no outcome is required under every outcome.
- A slot listed under some outcome is never produced under the others: the engine refuses to resolve it there.

**Resolution.**
1. If the selected outcome's required slots validate, the disposition is `resolved` with that outcome.
2. If the process exits with a code that no `exit` outcome claims, the disposition is `execution_failed`, as today.
3. If the process exits successfully but matches no `output` outcome, or a required slot is missing or invalid, the disposition is `contract_failed`, with today's detail.

So "the answer is no" and "the gate broke" are always distinguishable.

**Without outcomes.** A Summon without `outcomes` has one implicit outcome on exit 0 (`resolved`), which is today's behaviour.

**Agent gates are not special.** An agent Summon is a process like any other. It writes files, or captured stdout through a slot `stream` adapter, into the CAS. Its outcome is selected from those artifacts or from its exit status by exactly the rules above. There is no agent-specific outcome channel or helper-protocol extension (owner decision 2026-11-07, resolving §11 Q6).

### 4.3 `when`, the admission condition

`when` is a predicate over facts:
- `{ source = "<producer>", outcome = "<name>" }` — over a declared outcome. This is the normal way to consume a decision.
- `{ output = "<producer>.<slot>.<field…>", <comparison> }` — over a resolved json artifact. It implies the artifact is required.
- `{ source = "<producer>", disposition = "…", detail = {…} }` — over a disposition, mainly failures.
- `{ source = "<producer>", attempt = … }` — over the attempt count, with today's restrictions.
- `{ exhausted = "<loop entry>" }` — over an exhaustion fact.
- `{ all = [...] }` — conjunction.
- `{ any = [...] }` — disjunction.

**Evaluation is once per anchor.** A predicate is evaluated once, when its anchor is complete (§5.2), never once per arriving fact.
- A predicate naming several parallel gates of one cohort is evaluated when all of them have settled. For example, `any [unit_tests: fail, integration_tests: fail]` waits for both shards.
- It then admits at most one Activation, however many alternatives hold.
- Fail-fast early evaluation is deferred (§11 Q8).

**Which `any` is admissible.** Its alternatives must lie within one cohort, so they are evaluated together, or along one gate chain, so they are ordered. In the chain case, a later producer is admitted only under an outcome of an earlier one that excludes the earlier alternative. `any [shard fails, tally: changes]` qualifies, because `tally` requires both shards to pass.

Other cross-producer alternatives remain the deferred alternative-subset join.

**Exclusivity between distinct claimants** is decided by enumeration. Each gate has a finite set of outcomes, so the joint outcome space of one cohort is finite. It also includes `cancelled` for members of a fail-fast group, under the §4.7 constraint, and its loop's exhaustion fact. Two triggers are exclusive when no joint assignment satisfies both. A continuation and an exit of the same loop are one example (§7.1).

Validation enumerates the space, bounded by a documented limit on the product of outcome counts per cohort; a larger cohort is refused. Dynamic populations from a fan-out are never enumerated. They are decided by a gate over their Gather (§4.6).

### 4.4 Loops

A loop entry declares its budget and its continuation together:

```toml
max_visits = { from = "invocation.<budget>", again = <when predicate> }
```

- **Occurrence 1** is admitted by the entry's ordinary requirements and `when`, which form its lead-in.
- **Occurrence n>1** is admitted when `again` holds for occurrence n−1, its `previous` sources have resolved, and its frontier is satisfied (§5.2).
- **Back edges are declared.** `again` and `previous` are the entry's **back-edge dependencies**. The back edge is declared, not inferred, which removes the inference ambiguity the recurrence reviews kept finding.
- **Exhaustion.** When `again` holds on the final allowed occurrence, the scheduler records an exhaustion fact instead of admitting a further occurrence.
- **Stateless retry.** It needs no `state`: `outcomes = { ok = { exit = 0 }, retry = { exit = 75 } }` plus `again = { source = "<self>", outcome = "retry" }`.

### 4.5 Defaults, sugar, removals

- **Default `when`.** With no `when`, a Summon runs when its frontier requirements have resolved (§5.2). For an acyclic graph that is exactly today's default-policy behaviour.
- **`after`.** `after = ["x"]` remains as sugar for `when = { source = "x", disposition = "resolved" }`.
- **Removed:**
  - `route`, `policy`, and `RouteRule` targets;
  - the `RouteTargetHasNoDerivedEdge` and "routed only on `resolved`" checks, which become satisfiability checks (§7.3);
  - route predicates move to `when`;
  - the reserved `otherwise` has no pull equivalent, and unclaimed outcomes end in default terminal outcomes (§6).
- **Unchanged:**
  - `state` (with `initial` and `previous`), `iteration`, the three-component references, and reserved names (recurrence plan §6.3 rules 8–10);
  - slots and shapes;
  - Capture and Publish boundaries.

### 4.6 Parallel gates and fan-out

**Static parallel gates.**
- Several gates that require the same artifact, such as test shards or review agents with different focus areas, run in parallel. Their producer declares nothing.
- A consumer that requires several of their outcomes (`when = { all = [...] }`), or their outcome-specific slots, is an ordinary AND-join on one cohort (§5.2).
- Complementary predicates over the same cohort are evaluated at the same completion point. So `all pass` and `any fail` are exclusive and together exhaustive.

**Dynamic fan-out.**
- A Summon emits a `collection`. For example, an agent splits a change into reviewable groups.
- The landed Expansion site maps a template over it (`docs/authored-surface-schema.md`, "Expansion sites and gathers"), and a Gather projects the terminal population.
- The template may be a gate. The Gather can project each member's declared outcome (new `member-outcome = true`) alongside its `member-slot` value.

**Population decisions are gates.** The landed design already says a Gather "has no Summon-style acceptance or output-branching policy", and that population decisions are "ordinary Summon computation over Gather-projected values".
- Under this model, that Summon is a gate, such as `tally` in §2.3, with outcomes like `approved` or `changes`.
- Predefined reusable gates (all-approve, any-approve, quorum) are composition conveniences over the projection, not privileged Gather modes, as the landed design anticipated.

**Composition.**
- A fan-out may sit inside a loop. Each occurrence re-expands, and expansion and Gather identity are scoped to the occurrence path.
- A population gate may be a loop's continuation gate, as `tally: changes` is in §2.3.
- Static parallel gates may themselves be expansion templates.

### 4.7 Concurrency groups and fail-fast

**The default is to run to completion.** Every admitted Activation runs to its own terminal disposition. Parallel gates are not stopped because a sibling failed: sharded agent review, for example, wants every shard's review.

**Fail-fast is declared explicitly** on a concurrency group:

```toml
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]   # Summons, or one expansion site
fail-fast = { stop-on = ["fail", "execution_failed", "contract_failed"] }
```

- **Members** are Summons that run in parallel in one cohort, or a single expansion site whose population is the group.
  - Validation refuses a group whose members do not share one anchor producer, or where one member is an ancestor of another.
  - Membership is declared on the group, not on the member: members need not know they are grouped.
  - Groups, Summons, expansion sites, and gathers share one producer namespace.
- **`stop-on`** lists the member results that stop the group: declared outcome names and failure dispositions. Outcome names must be declared by every member that lists them, and `cancelled` itself cannot be listed. There is no implicit default: an author who wants fail-fast says what failing means.
- **Group occurrence.** A group occurrence is the set of member Activations anchored on one fact, for example one `implement` attempt. In a loop, each occurrence has its own group occurrence.

**The stop.** When a member settles with a `stop-on` result (after its own retries are exhausted), the scheduler records one group stop fact for that group occurrence, in the same transaction as the triggering member's settlement.
- **Members not yet started** settle `cancelled` without a Waking.
- **Running members** are stopped through the runtime's existing timeout path: termination, a grace period, then a forced kill. They settle `cancelled`, unless they settled first.
- **Artifacts.** A cancelled member resolves no artifacts. Partial output is discarded, never written to the CAS.
- **Settled members** keep their results.
- **Simultaneous triggers.** If two members reach `stop-on` results concurrently, one group stop fact wins by the registry's ordinary same-key rule, and the other result is still recorded as that member's own disposition.

**Determinism.** Which members end `cancelled` rather than with their own result depends on timing, and is recorded as fact rather than recomputed.
- Admission must not depend on that timing.
- Exclusivity enumeration (§4.3) therefore includes `cancelled` in each fail-fast member's outcome space, under the constraint that a group stop implies at least one `stop-on` result.
- So `any shard: fail` versus `all shards: pass` stays exclusive and exhaustive over the `fail` outcome: some shard answered `fail`, or none did.
- A predicate whose truth would depend on which siblings got cancelled is refused, for example `when = { source = "e2e_tests", outcome = "fail" }` alone in a fail-fast group. The message suggests a cohort predicate.

**Restrictions.**
- A Publish boundary cannot be a group member: an external effect cannot be safely cancelled.
- A member's `attempt` retries complete before the member's result counts toward `stop-on`.
- Resume never re-runs a `cancelled` member. The group stop is authoritative.

**Outcome counting.** `cancelled` is not a failure leaf. The triggering member's own result determines how the path is handled and counted. `report` shows cancelled members as a separate subcount under the group stop, and `why` names the stop and its trigger.

## 5. Computed topology and admission

### 5.1 Static topology

- **Dependency graph.** There is one edge `P → C` for every fact source `P` named by `C`: `from`, `stdin`, `evidence-from`, `when` sources, `initial`, `previous`, and `again` sources. It is the only graph.
- **Loops.** Loops are the cycles of this graph. Each must close through exactly one loop entry's back-edge dependencies (§4.4).
  - Removing every entry's back-edge dependencies must leave a DAG: the **acyclic skeleton**.
  - Loops must form a proper loop forest (recurrence plan §6.3 rule 1).
  - Because back edges are declared, no edge depends on inferred structure, and nothing is circular.
- **Lead-ins.** A loop entry's lead-in dependencies are all its other requirements.

### 5.2 Admission

**Frontier.** A Summon `C`'s requirements are every fact source it names. Its **frontier** is the requirements whose producers are not strict ancestors, in the acyclic skeleton, of another requirement's producer.

`C` is admitted in scope `S` when:
1. its frontier facts are final in `S`, meaning their Activations have settled;
2. its `when` holds on them, or on facts in their history;
3. every other requirement resolves through the frontier's history.

The frontier facts are the admission's **anchor**.

Examples:
- `review` in §2.3 requires `tally.approval`, `implement.work`, and `plan.draft`. `tally` is downstream of both other producers, so the frontier is `tally.approval` alone, and that slot exists only under `tally: approved`.
- `split` in §2.3 requires outcomes of `unit_tests` and `integration_tests`. Neither is an ancestor of the other, so both are frontier. `split` is an AND-join, and their cohort is the `implement` Activation both consumed.
- `review` occurrence n+1 in §2.2 has `again` source `decide` and `previous` source `fold`. `fold` is downstream of `decide`, so the frontier is `fold.plan`.

**Input resolution.** Every non-frontier requirement resolves to the nearest Activation of its producer in the anchor's causal history: the chain of recorded admission anchors. That is the attempt the gate judged, and the plan that led to it. If there is none, the requirement is unsatisfied (§6). The selected facts are pinned in `ResolvedInputSet` at authorization, as today. No value is carried on an edge record.

**Joins.** A frontier spanning several producers is an AND-join.
- Its anchor facts must share one scope occurrence and one **cohort**: the most recent fact all their histories have in common. That is today's structured-fork rule, with the cohort found from history rather than from a route decision.
- A join whose cohort cannot be proven unique statically is refused.
- Cross-cohort and cross-producer alternative joins remain deferred.

**Loops.**
- Admission by ordinal, path-scoped occurrence identity, and per-parent-occurrence restart apply as in recurrence plan §6.3 rule 2 and §6.5.
- Occurrence 1 is anchored on its lead-in frontier.
- Occurrence n>1 is anchored on its back-edge frontier from occurrence n−1.

**Scope of a consumer.** A consumer anchored on facts of a loop's members, but outside that loop, is scoped to the exiting occurrence's path. A side branch keeps its own occurrence identity.

### 5.3 Records

Producer-owned `RouteDecision` is replaced by a consumer-owned **`AdmissionDecision`**:
- **Key:** `(continuation, consumer, scope occurrence, unordered anchor fact IDs)`.
- **Body:** the matched `when` predicate, or the default.
- **Admission:** it is admitted once per key, in the same transaction that creates the Activation and, where relevant, the `LoopVisit`.

A same-key claim with a different body is a divergent claim, handled as today.

**`EdgeObligation`.** It is reduced to a projection of `AdmissionDecision` anchors, or removed. §11 decides which.

**`JoinDecision`.** It becomes an `AdmissionDecision` whose anchor spans several producers.

**`TerminalOccurrence`.** It is derived per §6.

**`GroupStop`.** A new record keyed by `(continuation, group, group-occurrence anchor)`, with the triggering Activation. It is admitted with the triggering settlement, and drives the `cancelled` settlements (§4.7).

## 6. Unclaimed facts, quiescence, and terminal outcomes

**Claims.** A settled Activation's facts are **claimed** in scope `S` when some `AdmissionDecision` in `S` anchors on them.

**Potential claimants.** These are known statically: the Summons whose `when`, `again`, or frontier requirements name this producer, or one of its outcomes or outcome-specific slots.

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
- joined paths count once;
- `cancelled` group members are not failure leaves. They are reported under their group stop (§4.7).

## 7. Guardrails

### 7.1 Decisions are gate outcomes, and loops are gate-anchored

A **gate** is a Summon that declares `outcomes`. A **gate chain** is a sequence of gates in which each later gate is admitted only under an outcome of the one before. For example, test shards then `tally`, where `tally` (through `split` and the review fan-out) requires every shard to pass. Parallel gates in one cohort count as one link of a chain (§4.6).

**Gate-anchored loop rule.** These are located refusals:
1. **Continuation.** A loop's `again` must be a predicate over outcomes of gates that are members of that loop, possibly through exclusive `any` alternatives along one gate chain (§4.3). It may also reference that loop's state or iteration facts.
2. **Exit.** Take any Summon outside loop `L` whose frontier includes a fact of a member of `L`. It must be anchored on one of the following:
   - an outcome of `L`'s gate chain that is provably exclusive with every `again` alternative, decided by enumeration (§4.3). For example, `tally: approved` versus `tally: changes`, or a shard failing, which excludes `tally` entirely;
   - an outcome-specific slot of such an outcome, as `review` is through `tally.approval`;
   - `L`'s exhaustion fact.

   Otherwise it would trigger on every occurrence. The refusal names the problem: *"`review` would trigger on every `implement` occurrence: its frontier `implement.work` resolves on every attempt. Anchor it on a gate outcome that excludes `implement`'s `again`, such as a Summon that answers 'is implementation complete?'."*
3. **One continuation per occurrence.** Because the exit and continuation anchors of `L` are exclusive outcomes of one gate chain, each occurrence either continues `L` or exits it, never both. A parent loop therefore receives at most one continuation token per occurrence of `L` (recurrence plan third review, M3).

**Coverage, reported but not refused.**
- `giwri check` lists every declared outcome that no `when`, `again`, or outcome-specific requirement claims.
- It also lists every failure disposition of a Summon whose consumers all require its artifacts.
- These end in default terminal outcomes at runtime (§6).

This replaces the earlier predicate-exclusivity proofs over arbitrary enum comparisons. Exclusivity is now a property of declared outcomes, proved once per gate (§4.2), and of gate-chain structure.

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
- **Single continuation token (M3):** guaranteed structurally by the gate-anchored loop rule (§7.1). Continuation and exit are exclusive outcomes of one gate chain.
- **"Unique" ancestry (M4):** replaced by nearest-in-anchor-history resolution (§5.2), with selections pinned in `ResolvedInputSet`.
- **Exhaustion versus the `RouteDecision` record (D3):** removed. Exhaustion is a fact, and its handler is an ordinary `when`.
- **Back-edge inference ambiguity:** removed. A loop's back edge is its entry's declared `again` and `previous` (§4.4).
- **Lead-in join model (D2):** an `AdmissionDecision` anchored on lead-in facts.
- **Nested ordinal-1 cause (D4):** the `AdmissionDecision` is the recorded cause.
- **Provenance off obligations (D5):** `ResolvedInputSet` and the `AdmissionDecision` anchor.
- **Side-branch scope (M2):** §5.2 scope rule.
- **Quiescence (D1):** §6.

The recurrence plan keeps:
- its state and iteration surface (§3, §6.1, §6.3 rules 8–10);
- path identity (§6.5 table, re-keyed on `AdmissionDecision`);
- loop-forest structure (rule 1), with back edges now declared rather than inferred;
- admission by ordinal (rule 2, restated on anchors);
- budgets and ceilings (rule 11).

Its rules 3, 4, 7, and 12 and its specimens are rewritten in pull form once this plan is approved. §2.3 here already supersedes its §6.5 specimen.

## 9. Migration

There is no public release, and the parser is latest-only by owner decision, so there is no compatibility layer.

- **Grammar.** Remove `route` and `policy`. Add `when`, `outcomes` (with `exit`/`output` selectors and outcome-specific `slots`), `max_visits.again`, Gather `member-outcome`, and `[ritual.group.*]` with `members` and `fail-fast.stop-on`. `after` stays as sugar. Bump the authored schema version.
- **Ritual crate.** Replace `derive_edges` and `effective_policies` with dependency-graph construction. Move route-rule predicate parsing to `when`. Replace `check_route_edges` and `check_structured_joins` with §5.2 and §7 checks.
- **Domain.** Add the `cancelled` disposition to `Disposition` (`crates/giwri-domain/src/terminal_classification.rs`). Its detail carries the group, the triggering Activation, and whether the member had started. Update the GatherPopulation disposition table.
- **Engine.** Add the `GroupStop` record and stop path, reusing the runtime's timeout termination. Record the selected outcome on `resolved` Activations, and map unclaimed exit codes and unmatched output selectors to `execution_failed` and `contract_failed`. Replace producer-side route evaluation with consumer-side admission evaluation over settled facts:
  - add the `AdmissionDecision` record and transaction;
  - re-key recovery;
  - rework or remove `EdgeObligation` (§11).
- **Command line.** Change `why`, `report`, and `resume` to render admissions and anchors, and add the computed-graph view.
- **Docs.** Supersede `docs/control-execution-semantics.md` (its §286 states that activation is "a producer-side declared output policy, not … a consumer-side gating rule"), `docs/typed-value-flow-design.md`'s scheduler-decision section and the contract's route, join, and obligation paragraphs. Update `docs/authored-surface-schema.md`.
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
5. **Review loop** (§2.2). Cover:
   - occurrence n+1 waiting for `fold.plan`, its frontier, not for `decide: revise`;
   - handled exhaustion to `report`;
   - the §7.1 refusal when `report`'s `when` is removed.
6. **Feature loop** (§2.3). Use scripted gate answers: planning revises once, the integration shard fails once, one of three code reviews requests changes once, and the outer review revises once then accepts. Prove each of these:
   - nested restart with fresh budgets;
   - `review` triggered only by `tally.approval`, with `implement.work` and `plan.draft` resolving to the approved attempt and the plan that led to it;
   - `again` taken through both gate-chain alternatives;
   - `escalate` on implementation exhaustion;
   - an unhandled outer exhaustion becomes an `exhausted` terminal outcome.
7. **Quiescence.** A claimant made impossible late, after a slow unrelated branch settles, produces its terminal outcome only then, never earlier.
8. **Crash and resume.** Cover each point: before an `AdmissionDecision`, after it, and mid-join. Each yields identical admissions without re-evaluation.
9. **Guardrail diagnostics.** Each §7 refusal and coverage report is located and names the facts involved. This includes the toy-loop refusal, where `review` reads `implement.work` with no gate between them, and a non-exclusive cross-producer `any`.
10. **Declared outcomes.** Cover each of these:
   - `tests` exit 1 records `resolved` with outcome `fail`, not `execution_failed`;
   - exit 2 records `execution_failed`;
   - `tally` exiting 0 without `approval` records `contract_failed` with missing-slot detail, plus the inferred unsatisfied-input outcome for `review`;
   - an agent gate whose outcome is selected from a captured-stdout slot behaves exactly like one selected from a file slot;
   - overlapping selectors are refused at validation.
11. **Stateless retry.** An `ok`/`retry` exit-code gate with `again` on its own outcome, no `state`.
12. **Parallel gates.** Run two test shards on one artifact under every outcome combination. In each case:
    - `split` (`all pass`) and `implement`'s `again` (`any fail`) are evaluated exactly once, after both settle;
    - exactly one of them admits;
    - completion order never changes the result;
    - a slow passing shard delays a fast failing shard's continuation until it settles.
13. **Review fan-out.** `split` emits three groups, and three `code_review` members run in parallel. The Gather projects outcomes, and `tally` decides. Cover:
    - one `changes` member continues the loop;
    - an empty collection, where `tally` sees an empty population;
    - a member that fails execution, with a Gather projection of the failure and `tally`'s handling;
    - per-occurrence re-expansion inside the loop.
14. **Exclusivity enumeration.** Refuse a continuation and exit pair that some joint shard outcome satisfies at once. Refuse a cohort whose outcome product exceeds the documented limit.
15. **Fail-fast group.** Use the three test shards with `e2e_tests` slow. Cover:
    - `unit_tests: fail` stops `e2e_tests` mid-run (`cancelled`, started) and never starts a queued shard (`cancelled`, not started);
    - no partial e2e artifact reaches the CAS;
    - `implement`'s `again` admits exactly once;
    - all pass gives no stop;
    - two near-simultaneous failures record one stop;
    - the same Ritual without the group runs every shard to completion;
    - an unshared-anchor group and a Publish member are refused;
    - a predicate that depends on which siblings were cancelled is refused;
    - resume after a stop does not re-run cancelled members.

For every fixture, assert `AdmissionDecision` anchors, `ResolvedInputSet` identities, `LoopVisit` paths, terminal outcomes, and `why` output. Vary completion order and assert identical results.

## 11. Open questions

1. **`EdgeObligation`.** Keep it as a projection of anchors, useful for `report`'s live frontier, or remove it and derive the frontier from admissible-but-unadmitted Summons?
2. ~~**Loop-entry trigger spelling.**~~ Resolved 2026-11-07: `max_visits.again` declares occurrence n>1's condition, and the entry's `when` and requirements declare occurrence 1's (§4.4).
3. ~~**`any` scope.**~~ Resolved 2026-11-07: successive gates need cross-producer `any`. It is allowed when its alternatives are provably exclusive along one gate chain (§4.3).
4. **Coverage strictness.** Should an unclaimed declared outcome of a loop's gate be refused rather than reported?
6. ~~**Agent gates and outcomes.**~~ Resolved 2026-11-07: agent Summons are ordinary processes. Outcomes come from their CAS artifacts, including captured stdout, or their exit status (§4.2).
7. ~~**Multi-gate ordering.**~~ Resolved 2026-11-07: parallel gates are AND-joined, and they compose with dynamic fan-out (§4.6).
8. ~~**Fail-fast.**~~ Resolved 2026-11-07: it is authorable through an explicit concurrency group with `fail-fast.stop-on`. Without a group, everything runs to completion. Stopped members settle with the new `cancelled` disposition (§4.7).
9. **Gather outcome projection.** `member-outcome` changes the frozen GatherPopulation schema-1 encoding (`docs/authored-surface-schema.md:367`). Confirm the schema bump, and how failed or skipped members appear in the projection.
5. **Publish.** Publish effects and ambiguity (`publish_ambiguous`) under consumer-declared admission: confirm that nothing about effect attempts depends on producer routing.

## 12. Non-goals

- Cross-producer alternatives that are not exclusive along one gate chain (alternative-subset joins), cross-cohort joins, and parallel sibling loops.
- An expression language in `when` or outcome selectors beyond today's route-predicate comparisons.
- Dynamic graph expansion or runtime-discovered Summons. The topology is static and computed at validation.
- Compatibility with push-era authored Rituals.

## 13. Review protocol

Write §10 fixtures 1, 2, 5, and 6 in this syntax. Give them, without this plan, to a reviewer unfamiliar with the implementation, and ask them to say what runs, in what order, and why. Then run a blind code-grounded review of §§4–7, verifying them against the landed scheduler, records, and contract. Per the fold rule, re-review every fold.

## 14. Change log

- **2026-11-07, first draft.** Pull-based control adopted.
- **2026-11-07, gate model (owner).** The feature-loop concern was a Ritual-design error: work and judgment belonged in separate Summons. Folded in four changes:
  - **declared outcomes** (§4.2), which separate "the answer is no" from execution failure;
  - **frontier triggers** (§5.2), so consumers of outcome-specific slots need no `when`;
  - **the gate-anchored loop rule** (§7.1), replacing predicate-exclusivity proofs;
  - **exclusive cross-producer `any`** along one gate chain (§4.3).

  Loop continuation became `max_visits.again`, and back edges are declared. §2.2 and §2.3 were rewritten with real gates. This fold has not been reviewed.
- **2026-11-07, parallel gates and fan-out (owner).** Folded in three decisions:
  - **agent gates** are ordinary processes, with outcomes selected from CAS artifacts or exit status (§4.2);
  - **parallel gates** AND-join, with predicates evaluated once per completed cohort and exclusivity decided by enumerating finite outcome spaces (§4.3);
  - **dynamic fan-out composes.** An expansion of gate templates is projected by a Gather with member outcomes, and decided by an ordinary population gate (§4.6).

  §2.3's implementation loop now has two parallel test shards and an agent-split review fan-out tallied by a gate. This fold has not been reviewed.
- **2026-11-07, concurrency groups (owner).** Fail-fast is authorable through an explicit `[ritual.group.*]` with `fail-fast.stop-on`, and the default is to run everything to completion. A new `cancelled` disposition and `GroupStop` record cover stopped and never-started members. Exclusivity enumeration includes cancellation, and predicates that depend on cancellation timing are refused (§4.7). The feature loop's test shards are now a fail-fast group, while its review fan-out runs to completion. This fold has not been reviewed.
