# Plan: consumer-declared admission (pull-based control)

**Date:** 2026-11-07, revision 2. This is a coherent rewrite after the first review round (§15).
**Status:** Proposed design. Revision 2 has not been reviewed. Implementation is **not authorized**.
**Scope:** Replace GIWRI's producer-routed (push) control model with consumer-declared admission (pull). A Summon declares its outputs, its inputs, and the conditions under which it runs. The scheduler computes the execution graph from those declarations.

**Supersedes, once approved:**
- producer-side `route` and `policy`;
- the producer-owned `RouteDecision` admission model;
- the binding-derived join rule (`docs/bounded-recurrence-v1-contract.md:117`);
- the producer-side activation rule in `docs/control-execution-semantics.md:286`.

**Rebases:** `agent-plans/2026-10-10-recurrence-input-dataflow-redesign.md`. See §10.

**Designs for, without implementing:** runtime Expansion/Gather. It is a later plan. §4.8 fixes the control-flow contract it must meet, so that this design and its syntax already work with it.

## 1. Decision

> **A Summon never names its consumers.** It records facts: artifacts in the CAS, one terminal disposition with its detail, and, for a gate, one declared outcome. Every Summon declares what it needs (`input`, `stdin`) and when it runs (`when`, and `again` for a loop entry). Whether a Summon runs is a deterministic function of recorded facts.

The owner decided this on 2026-11-07, after comparing push and pull directly.

**Provenance.**
- The comparative research adopted Bazel/Nix-style declared inputs for data (`docs/workflow-tooling-failure-matrix-research.md:94-129`, "ADAPT").
- The control layer was nevertheless built push-based (`docs/typed-value-flow-design.md:65`, `docs/control-execution-semantics.md:286`).
- Three reviews of the recurrence plan traced most of their defects to that mismatch: a binding was both a pull data requirement and a push-routed edge.

**Why pull fits GIWRI.**
- **Uniform causality.** Data and control share one causal model: every admission and every input resolves against recorded immutable facts.
- **Idempotent admission.** Admission is a pure function of facts. Any coordinator computes the same answer, so admission is idempotent by key and needs no producer-side decision about successors. That matches the preference for decentralized operation and idempotent merge.
- **Locality.** Adding a repair Summon, a tracker, or a second reviewer never edits the producer. Fan-out and parallel paths fall out of the dependency graph.

**What push did better, and how pull keeps it.**
- **A choice in one place.** Kept by gates: declared, exclusive outcomes (§4.2).
- **Immediate "nothing handles this".** Kept by quiescence and default terminal outcomes (§6).
- **"What runs after B".** Kept by the computed-graph view (§7.3).

## 2. Examples first

### 2.1 Repair on a missing artifact

```toml
[ritual]
name = "repair-example"
entries = ["a"]
default-runtime = "local"

[ritual.runtime.local]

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
# No `when`: D runs once `b.file` has resolved.

[ritual.summon.c]
command = ["scripts/repair"]
when = { producer = "b", disposition = "contract_failed", detail = { code = "slot_missing", slot = "file" } }
input = [
  { from = "a.context", target = "/in/context", access = "read" },       # the A that B consumed
  { from = "b.disposition", target = "/in/b-result.json", access = "read" }, # B's recorded result
  # A retained candidate, if B wrote an invalid `file`; absent when B wrote none.
  { evidence-from = "b.file", target = "/in/b-candidate.json", access = "read", optional = true },
]
```

- **D** runs when `b.file` exists. **C** runs when B finished without it. Neither is named by B.
- **`a.context` in C** resolves to the A Activation that B consumed (§5.3), never "the latest A".
- **`b.disposition`** is B's recorded result as a json fact: disposition, detail, and outcome (§4.1). It is not a slot B wrote.
- **`evidence-from b.file`** is optional. Under `slot_missing` no candidate exists, so it is absent. If C also handled an invalid `file`, it would receive the retained candidate.
- **Unhandled crash.** If B crashes (`execution_failed`), neither C nor D can run. Once that is final, the path ends in a recorded terminal outcome whose message names the gap (§6): *"`b` ended `execution_failed`. `d` required `b.file`. No Summon handles this outcome."*

### 2.2 The review loop

```toml
[ritual]
name = "review-loop"
entries = ["prepare"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.argument.max_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 3

[ritual.summon.prepare]
command = ["scripts/select-plan"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }

[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
# First visit: runs when its inputs resolve (here, `prepare.plan` through `initial`).
# Later visits: `again` says when the loop continues (§4.4).
again = { producer = "decide", outcome = "revise" }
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
outcomes.revise = { value = "assessment.verdict", eq = "revise" }
outcomes.done = { value = "assessment.verdict", eq = "done" }

[ritual.summon.fold]
command = ["scripts/fold"]
when = { producer = "decide", outcome = "revise" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }

[ritual.summon.report]
command = ["scripts/report"]
when = { any = [{ producer = "decide", outcome = "done" }, { exhausted = "review" }] }
input = [
  # The plan this visit reviewed. On exhaustion that is the final visit's plan.
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

| Step | Round 1 (`revise`) | Round 2 (`done`) |
| --- | --- | --- |
| `review` receives `review.state.plan` | `prepare.plan` (`initial`) | round 1's `fold.plan` (`previous`) |
| `summarize` ∥ `check`, then `decide` | run; `decide: revise` | run; `decide: done` |
| `fold` | runs on round 1's plan and assessment | not admitted (`decide: done`) |
| `review` round 2 | admitted when `fold.plan` resolves (§4.4) | — |
| `report` | — | receives round 2's reviewed plan and assessment |

**Exhaustion.** Suppose round `max_rounds` ends with `decide: revise`. The scheduler records the exhaustion fact when `decide` settles (§4.4), and `report` claims it. `fold` is a continuation-only Summon: it only feeds the next round. So it is not admitted on an exhausted round, and no Waking is wasted.

### 2.3 The feature loop

This is the owner's design-and-implement loop, with every decision made by a gate.
- **Planning** loops until an agent says the plan is ready.
- **Implementation** passes three test suites run as one fail-fast group. An agent then splits the change into reviewable groups, which fan out to one review agent each. A gate tallies the reviews.
- **The outer loop** restarts at `prep` when the final review asks for another feature round.
- **Nested restart.** Every inner loop restarts at visit 1 with a fresh budget in each outer round (§4.4).

```toml
giwri_schema = "0.6.0" # illustrative; no parser change has been made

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

# ── Outer loop: one feature round per visit ──────────────────────────
[ritual.summon.prep]
command = ["scripts/prep"]
max_visits = { from = "invocation.feature_rounds" }
again = { producer = "review", outcome = "revise" }
state.feedback = { kind = "json", shape = { type = "string", max_bytes = 4096 }, initial = "invocation.brief", previous = "review.feedback" }
input = [
  { from = "prep.state.feedback", target = "/in/feedback.json", access = "read" },
  { from = "prep.iteration.number", env = "FEATURE_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.brief = { path = "/out/brief", kind = "tree" }

# ── Planning loop ────────────────────────────────────────────────────
[ritual.summon.plan]
command = ["agents/plan"]
max_visits = { from = "invocation.plan_rounds" }
again = { producer = "plan_check", outcome = "revise" }
# `plan.state.draft` is the draft this visit starts from; `plan.draft` is the one it writes.
state.draft = { kind = "tree", initial = "prep.brief", previous = "plan.draft" }
input = [
  { from = "plan.state.draft", target = "/in/draft", access = "read" },
  { from = "plan_check.notes", target = "/in/last-check.md", access = "read", optional = true }, # why revising
  { from = "plan.iteration.number", env = "PLAN_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.draft = { path = "/out/draft", kind = "tree" }

[ritual.summon.plan_check]             # agent gate: "is the plan ready?"
command = ["agents/plan-check"]
input = [{ from = "plan.draft", target = "/in/draft", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.verdict = { path = "/out/verdict.json", kind = "json", shape = { type = "object", fields = { ready = { type = "boolean" } } } }
slots.notes = { path = "/out/notes.md", kind = "file" }
outcomes.ready = { value = "verdict.ready", eq = true }
outcomes.revise = { value = "verdict.ready", eq = false }

# ── Implementation loop ──────────────────────────────────────────────
[ritual.summon.implement]
command = ["agents/implement"]
max_visits = { from = "invocation.impl_rounds" }
# First visit: planning said ready, or planning ran out of rounds (best draft so far).
when = { any = [{ producer = "plan_check", outcome = "ready" }, { exhausted = "plan" }] }
# Later visits: the tests failed, or the code reviews asked for changes.
again = { any = [{ producer = "test_shards", outcome = "fail" }, { producer = "tally", outcome = "changes" }] }
state.work = { kind = "tree", initial = "project.capture", previous = "implement.work" }
input = [
  { from = "implement.state.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
  # Why this visit is a retry. Each resolves only if the previous visit produced it.
  { from = "test_shards.disposition", target = "/in/last-tests.json", access = "read", optional = true },
  { from = "unit_tests.report", target = "/in/last-unit.txt", access = "read", optional = true },
  { from = "integration_tests.report", target = "/in/last-integration.txt", access = "read", optional = true },
  { from = "e2e_tests.report", target = "/in/last-e2e.txt", access = "read", optional = true },
  { from = "tally.requested", target = "/in/requested.md", access = "read", optional = true },
  { from = "implement.iteration.number", env = "ATTEMPT" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }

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

# A composite gate. Consumers see only the group's outcome, never a member's,
# so cancellation timing can never change what runs next (§4.7).
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]
fail-fast = { stop-on = ["fail", "execution_failed", "contract_failed"] }
outcomes.pass = { all = "pass" }
outcomes.fail = "stopped"

[ritual.summon.split]
command = ["agents/split-for-review"]
when = { producer = "test_shards", outcome = "pass" }
input = [
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.groups = { path = "/out/groups", kind = "collection" }

# Dynamic fan-out: one review agent per group. Expansion/Gather runtime is a
# later plan; this is the control-flow contract it must honour (§4.8).
[ritual.expansion.code_reviews]
template = "code_review"
collection = "split.groups"
key = "group_id"                       # a field of each collection item
item = { target = "/in/group.json", access = "read" }

[ritual.summon.code_review]            # agent gate template; admitted only by its expansion site
command = ["agents/code-review"]
input = [{ from = "implement.work", target = "/in/work", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "json", shape = { type = "object", fields = { approve = { type = "boolean" } } } }
outcomes.approve = { value = "notes.approve", eq = true }
outcomes.changes = { value = "notes.approve", eq = false }

[ritual.gather.code_review_results]
expansion = "code_reviews"
member-slot = "notes"
member-outcome = true                  # project each member's outcome alongside its notes
slots.population = { kind = "collection" }   # an engine value; no path adapter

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
when = { producer = "tally", outcome = "approved" }
input = [
  { from = "tally.approval", target = "/in/approval.md", access = "read" },
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
  { from = "prep.iteration.number", env = "FEATURE_ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.decision = { path = "/out/decision.json", kind = "json", shape = { type = "object", fields = { accept = { type = "boolean" } } } }
slots.feedback = { path = "/out/feedback.json", kind = "json", shape = { type = "string", max_bytes = 4096 } }
outcomes.accept = { value = "decision.accept", eq = true }
outcomes.revise = { value = "decision.accept", eq = false, slots = ["feedback"] }

[ritual.summon.deliver]
command = ["scripts/deliver"]
when = { producer = "review", outcome = "accept" }
input = [{ from = "implement.work", target = "/in/work", access = "read" }]

[ritual.summon.escalate]
command = ["scripts/escalate"]
when = { exhausted = "implement" }
input = [
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "test_shards.disposition", target = "/in/tests.json", access = "read" },
  { from = "unit_tests.report", target = "/in/unit.txt", access = "read", optional = true },
  { from = "integration_tests.report", target = "/in/integration.txt", access = "read", optional = true },
  { from = "e2e_tests.report", target = "/in/e2e.txt", access = "read", optional = true },
  { from = "tally.requested", target = "/in/requested.md", access = "read", optional = true },
]
# Outer exhaustion (`prep` out of feature rounds) is handled by nothing, so it
# ends as an `exhausted` terminal outcome.
```

| Question | Answered by | Consumed by |
| --- | --- | --- |
| Is the plan ready? | `plan_check` (agent) | `plan`'s `again` (revise); `implement`'s first visit (ready) |
| Do the tests pass? | `test_shards` group: three deterministic suites, fail-fast | `split` (pass); `implement`'s `again` (fail) |
| How should the change be reviewed? | `split` (agent; emits a collection, not a gate) | `code_reviews` expansion |
| Does this group look right? | `code_review` (agent, one per group, all run to completion) | `code_review_results` Gather |
| Did every review approve? | `tally` (deterministic, over the Gather) | `review` (approved); `implement`'s `again` (changes) |
| Is the feature acceptable? | `review` (agent) | `deliver` (accept); `prep`'s `again` (revise) |

**One feature round, scripted.**

| Event | What runs |
| --- | --- |
| Feature round 1 | `prep` visit 1 |
| Planning: revise once | `plan`#1 → `plan_check: revise` → `plan`#2 (receives `plan_check.notes`) → `plan_check: ready` |
| Implementation attempt 1: integration fails | Fail-fast cancels the other two suites, and `test_shards: fail` |
| Implementation attempt 2: one review requests changes | Receives the shard reports and `test_shards.disposition`. All suites pass, `split` makes three groups, three reviews run, one says `changes`, so `tally: changes` |
| Implementation attempt 3: all approve | Receives `tally.requested`. Suites pass and all reviews approve, so `tally: approved` |
| Outer review | `review: accept` → `deliver` |

## 3. Facts a Summon records

A settled Activation records:
- the **artifacts** it resolved into the CAS, one per declared slot it produced and validated;
- exactly one **disposition**: `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, `skipped`, `publish_ambiguous`, or the new `cancelled` (§4.7), with its **detail**;
- for a `resolved` Activation of a gate, exactly one declared **outcome** (§4.2).

The scheduler records:
- `LoopVisit` facts and **exhaustion** facts (§4.4);
- **group results** and `GroupStop` facts (§4.7);
- **`AdmissionDecision`s** (§5.4).

Facts are immutable. A Summon writes nothing about successors.

## 4. Authored surface

### 4.1 Inputs

The landed spelling of `input` and `stdin` is unchanged. `from` names a source. Each input has one delivery: `target` with `access`, or `env`.

- **`optional = true`** makes an input deliverable only if its source exists.
  - **Resolution.** An optional input resolves through history like any other input (§5.3). If no matching fact exists in the permitted history, it is **absent**: no file is materialized at `target`, and no variable is set for `env`.
  - **Never awaited.** An optional input is never part of a frontier. It cannot delay admission, so its producer must not be able to settle after the anchor. Validation requires its producer to be an ancestor of every frontier fact in the acyclic skeleton, or to be in an earlier visit reached only through history.
  - **Recorded.** Absence is recorded in `ResolvedInputSet` as an explicit absent source.
- **`<producer>.disposition`** is a reserved fact source. It is a json value `{ disposition, detail, outcome }` describing the producer's settled result. It is not a slot the producer wrote, and the name `disposition` becomes a reserved slot name.
  - It is how a repair or escalation Summon receives "what happened".
  - It replaces the `evidence-from` misuse in revision 1's §2.1, where the evidence for a missing slot does not exist.
- **`evidence-from`** keeps its landed meaning: the retained candidate of a slot after `execution_failed` or `contract_failed`. With `optional = true` it is easy to author, because it is absent when no candidate was retained.
- A non-optional `from` is satisfiable only by a resolved artifact, or by a settled result for `.disposition`.

### 4.2 Declared outcomes (gates)

A **gate** is a Summon or group (§4.7) that declares `outcomes`: named, mutually exclusive answers, each a *successful* execution.

```toml
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = [1, 2] }
outcomes.complete = { value = "verdict.complete", eq = true, slots = ["approval"] }
```

**Selectors.**
- **`exit`:** an exit code or list of codes.
- **`value`:** a comparison on a declared json slot field, with the landed comparison vocabulary.

A gate's selectors are all of one kind and pairwise disjoint, so they are exclusive by construction. Validation proves disjointness. A gate has at least two outcomes.

**Outcome-specific slots.**
- A slot listed in an outcome's `slots` is required under that outcome and never resolved under the others.
- A slot listed under no outcome is required under every outcome.

**Classification.**
1. If an exit outcome claims the exit code and that outcome's required slots validate, the disposition is `resolved` with that outcome.
   - This supersedes the contract's "a nonzero process has no successful JSON slot" for declared exit outcomes only.
   - `classify` (`crates/giwri-engine/src/terminal.rs:1033-1046`) must read slots for a claimed nonzero exit.
2. If no outcome claims the exit code, the disposition is `execution_failed`, as today. Retry (`attempt`) applies only here.
3. On an exit outcome or exit 0, if no `value` outcome matches, the disposition is `contract_failed`, with new detail code `outcome_unmatched`. If a required slot is missing or invalid, it is `contract_failed` with today's slot detail.

**Without `outcomes`.** A Summon has one implicit outcome on exit 0 (`resolved`), which is today's behaviour.

**Agent gates are ordinary processes.** An agent writes files, or captured stdout through a slot `stream` adapter, into the CAS. Its outcome is selected from those artifacts or from its exit status. There is no agent-specific channel.

**Outcomes and exact reuse.** The selected outcome is recorded in the `ActivationResolution`. It is part of the exact-reuse witness and is substituted together with the slot values (`crates/giwri-engine/src/reuse_lookup.rs:172-177`). This prevents a reused report from carrying an arbitrary outcome. Exit-selected outcomes are eligible for exact reuse only when the exit code is part of the recorded resolution.

### 4.3 `when`, the admission condition

`when` is a predicate over settled facts. Its keys replace the landed route-predicate spellings, whose `source` meant a value path (`crates/giwri-grammar/src/route_rule.rs:177-190`):
- `{ producer = "<p>", outcome = "<name>" }` — over a gate's declared outcome. This is the normal way to consume a decision.
- `{ value = "<p>.<slot>.<field…>", <comparison> }` — over a resolved json artifact. It implies that artifact is required.
- `{ producer = "<p>", disposition = "<d>", detail = {…} }` — over a disposition and its detail, mainly failures.
- `{ producer = "<p>", disposition = "<d>", attempt = {…} }` — over the governing physical outcome (exit code, signal, timeout), with today's restrictions (`crates/giwri-grammar/src/route_attempt.rs`).
- `{ exhausted = "<loop entry>" }` — over an exhaustion fact.
- `{ all = [...] }` — conjunction.
- `{ any = [...] }` — disjunction.

**Normal form.** Every `when` and `again` is normalized to disjunctive normal form. Each disjunct, a conjunction of atoms, is an **alternative** with its own frontier and anchor (§5.2).

**Exclusivity.** The alternatives of one predicate must be pairwise exclusive, decided by enumeration (§7.1). So at most one alternative can hold for a given cohort, and a Summon is admitted at most once per anchor. The `AdmissionDecision` records which alternative held.

**Cohorts are groups.** A predicate never names individual members of a group (§4.7). Parallel results are consumed through the group's outcome, which is evaluated once when the group occurrence completes. This replaces revision 1's comment-only "evaluated once when all shards settle".

### 4.4 Loops

A loop entry declares its budget and its continuation as two top-level keys:

```toml
max_visits = { from = "invocation.<budget>" }
again = <predicate>          # when the loop runs another visit
```

- **First visit.** It is admitted like any Summon: by its `when` and inputs, which form its lead-in.
- **Later visit n>1.** `again` must hold on facts of visit n−1. The visit is then admitted once its `previous` sources from visit n−1 have resolved.
- **Exhaustion.** It is decided when `again`'s alternative anchor settles, not when the `previous` sources resolve. If `again` holds on the final allowed visit, the scheduler records an exhaustion fact in the same transaction, instead of a continuation.
  - In §2.2 that happens when `decide` settles, so `fold` has not yet been admitted.
- **Continuation-only Summons.** A **continuation-only** Summon is a loop member whose facts are consumed only by the entry's back-edge dependencies (`again` and `previous`), possibly through other continuation-only Summons. `fold` is one.
  - On an exhausted visit, continuation-only Summons are not admitted.
  - Validation identifies them statically.
- **Back edges are declared.** The entry's back-edge dependencies are `again` and `previous`. Removing them from every loop entry must leave a DAG, the **acyclic skeleton**.
  - Loops must form a proper loop forest: disjoint or strictly nested, and siblings sequential (recurrence plan §6.3 rule 1).
- **Nesting.** Inner loops restart at visit 1, with a fresh budget, in each visit of their parent. Identity is path-shaped (`prep#2/implement#1`), as in recurrence plan §6.5.
- **Stateless retry.** `outcomes = { ok = { exit = 0 }, retry = { exit = 75 } }` plus `again = { producer = "<self>", outcome = "retry" }`. No `state` is needed.

### 4.5 Defaults, sugar, removals

- **Default `when`.** With no `when`, a Summon runs when its non-optional requirements have resolved, with admission anchored on its frontier (§5.2). For an acyclic graph that is exactly today's default-policy behaviour.
- **`after = ["x"]`** remains as sugar for `when = { producer = "x", disposition = "resolved" }`.
- **Removed:**
  - `route`, `policy`, and `RouteRule` targets;
  - the reserved `otherwise`;
  - the `RouteTargetHasNoDerivedEdge` and "routed only on `resolved`" checks, which become the satisfiability checks of §7.4.
- **Unchanged:**
  - `state` (`initial`, `previous`), `iteration`, three-component references, and reserved names (recurrence plan §6.3 rules 8–10);
  - slots and shapes;
  - Capture and Publish boundaries.
- **Newly reserved slot names:** `disposition`, `state`, `iteration`.

### 4.6 Parallel gates

- **Running in parallel.** Several Summons that require the same artifact run in parallel, and their producer declares nothing. Examples are test shards and review agents with different focus areas.
- **Joining their results.** To consume their results together, either:
  - declare a **group** (§4.7), a composite gate whose outcome is evaluated once all members settle; or
  - AND-join their outcome-specific slots or outcomes with `all`.
- **Restriction on `any`.** An `any` over several independent parallel producers is refused. Its alternatives would not be exclusive, and the result would depend on arrival. Declare a group instead.

### 4.7 Concurrency groups: composite gates

A group is a declared composite gate over parallel members. Consumers see only the group's outcome: they may not predicate on individual members' outcomes or dispositions. Validation enforces this, and it is easy to lint.

```toml
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]   # Summons, or one expansion site
fail-fast = { stop-on = ["fail", "execution_failed", "contract_failed"] }   # optional
outcomes.pass = { all = "pass" }
outcomes.fail = "stopped"
```

**Members.** Members are Summons in one cohort, or one expansion site whose population is the group.
- Validation refuses a group whose members do not share one anchor producer, or where one member is an ancestor of another.
- Membership is declared on the group, so members need not know they are grouped.
- Groups share the producer namespace with Summons, expansion sites, and gathers.

**Group outcome vocabulary.** It is deliberately small and closed:
- `{ all = "<r>" }` — every member's result is `r`;
- `{ any = "<r>" }` — at least one is;
- `{ at-least = <N or "P%">, of = "<r>" }` — a count or fraction of members have result `r`;
- `{ at-most = <N or "P%">, of = "<r>" }` — no more than that many do;
- `"stopped"` — the group's fail-fast stop fired, and is only legal with `fail-fast`.

Here `r` is a member outcome name or a failure disposition. Each member is counted by its settled result, after its own retries.

**Fractions count against the full membership** of the group occurrence (owner decision 2026-11-07). That includes members that were cancelled or never started. The denominator `n` is fixed when the group occurrence starts, and for an expansion it is the recorded population size. The comparison is exact rational arithmetic: `at-least P%` holds when count ≥ P·n/100, and `at-most P%` holds when count ≤ P·n/100.

**Exclusivity and exhaustiveness.** The outcomes must be pairwise exclusive. Validation decides this over the count space, which stays cheap even for large populations. A missing case is reported (§7.4).

**Precedence under fail-fast.** With `fail-fast`, `"stopped"` takes precedence. Every other outcome is evaluated only when no stop fired, which means every member completed and its full result is known.

**Quorum example: tolerating dissent without fail-fast.**

```toml
[ritual.group.reviewers]
members = ["security_review", "perf_review", "api_review"]
outcomes.approve = { at-least = 2, of = "approve" }
outcomes.changes = { at-most = 1, of = "approve" }   # a crashed reviewer counts as not approving
```

**Threshold example: tolerating flaky shards with fail-fast.**

```toml
[ritual.group.shards]
members = ["shard_runs"]               # one expansion site, e.g. 100 shards
fail-fast = { stop-on = ["fail", "execution_failed"], tolerate = "2%" }
outcomes.pass = "completed"            # no stop fired: at most 2% failed
outcomes.fail = "stopped"
```

`"completed"` is the complement of `"stopped"`, and is only legal with `fail-fast`.

Anything beyond count thresholds belongs in a gate Summon with named outcomes: weighted votes, a veto by one member, or per-member rules. A group occurrence whose settled members match no outcome settles `contract_failed` with detail `group_outcome_unmatched`. An example is a member failing execution when no `fail-fast` was declared.

**Group result.** It is recorded once per **group occurrence**: the member Activations anchored on one fact, such as one `implement` attempt.
- **Without fail-fast:** it is recorded when every member has settled.
- **With fail-fast:** it is recorded when every member has settled or been cancelled after a stop.

The result is consumable as `<group>.disposition`, with the triggering members named in its detail.

**Fail-fast.** It is opt-in, and the default is to run everything to completion. `stop-on` lists member outcomes and failure dispositions; it has no implicit default.
- **Tolerance.** `tolerate = <N or "P%">` (default 0) makes the group stop only when the count of `stop-on` results *exceeds* it. A fraction is taken against the full membership.
- **The stop.** When the count of members that settled with a `stop-on` result after their own retries exceeds `tolerate`, the scheduler records `GroupStop` for that group occurrence. Its key is `(continuation, group, group-occurrence anchor)` and its body is *only* that key, so concurrent stops by different members write identical records, not divergent claims.
- **Triggers.** The triggering members are derived from their own recorded dispositions.
- **Members not started** settle `cancelled` without a Waking.
- **Running members** are stopped through a new helper-protocol stop request: termination, a grace period, then a forced kill.
  - Today the only stop is the SIGKILL deadline armed inside the sandbox (`crates/giwri-sandbox/src/linux_namespaces.rs:11-18`, `crates/giwri-threshold/src/process.rs:653`).
  - A stopped member settles `cancelled` unless it settled first.
  - It resolves no artifacts, and partial output is never written to the CAS.
- **Determinism.** The count of `stop-on` results only grows, and cancellation happens only after it has exceeded `tolerate`. So `"stopped"` holds in exactly those runs where running every member to completion would also exceed it. Every non-`"stopped"` outcome is evaluated over complete results. The group outcome is therefore independent of completion order and of which siblings happened to be cancelled.
  - This is why only monotone count thresholds are allowed. A rule such as "a majority of the members that finished" would depend on timing.
  - Members' own artifacts may be read under `"stopped"`, threshold, `any`, and `"completed"` outcomes only as optional inputs, never as frontier requirements, because some members may lack them.
  - Under `{ all = "<outcome>" }` every member resolved with that outcome, so non-optional reads are allowed.
  - `report` lists tolerated failures under the group result.
- **Restrictions.**
  - A member with external-effect authority (a Publish boundary, or a Runtime granting network access) cannot be in a fail-fast group. Its cancellation would leave an effect ambiguous.
  - Resume consults `GroupStop` before replaying any member: a member Activation with no Waking settles `cancelled`, and a launched Waking with no result settles `cancelled` (started, outcome unknown), rather than being replayed under `ambiguous_retry` (`crates/giwri-engine/src/instance_recovery.rs:33-45`).
- **Counting.** `cancelled` is not a failure leaf. The group outcome determines what happens next. `report` shows cancelled members under their group stop.
- **Supersedes** the contract's "a successful terminal branch does not cancel a failed sibling", for fail-fast groups only.

**The new disposition `cancelled`** needs:
- a domain `Disposition` variant;
- a `DetailCode` (`group_stop`, with the group, whether the member had started, and the stop anchor);
- an `AttemptKind`;
- a sandbox `TerminalOutcome` (`crates/giwri-sandbox/src/boundary.rs:134`);
- a new GatherPopulation layout (§4.8).

### 4.8 Fan-out: the contract for Expansion/Gather (implemented later)

Runtime Expansion/Gather does not exist yet (`crates/giwri-engine/src/scheduler.rs:1124-1131`). The control-flow model and syntax above must work with it unchanged once it lands. This section is the contract that later plan must honour:

1. **Templates are admitted only by their expansion site.**
   - The site is an ordinary consumer. Its `collection` input is a requirement, and its anchor is the producer of that collection.
   - Each member's Activation is anchored on the site's anchor plus its item.
   - A template's own `input` entries are resolved through the member's anchor history. They never give the template a default admission of its own. This relaxes the landed rule refusing template inputs (`docs/authored-surface-schema.md:440`), because pull resolution makes them unambiguous.
2. **Members are unordered siblings of one cohort.**
   - A requirement on a template's slot from outside its expansion is refused: there is no "nearest" among concurrent members. Use the Gather.
   - Gathers and groups are the only ways to consume a population.
3. **Gather projection.** It has a new population layout and digest context (schema 2). Schema 1 is frozen and forbids a new disposition (`docs/gather-population-record-encoding.md:25-31, 204-222`). The new layout represents:
   - each member's outcome (`member-outcome = true`);
   - `cancelled`, with its detail;
   - resolved members with outcomes.
4. **Population decisions are gates.**
   - A gate over the Gather projection, such as `tally`, makes the decision, as the landed design already intends.
   - Alternatively, a group whose single member is the expansion site makes it with `all`, `any`, or `stopped`.
   - Predefined reusable gates (all-approve, quorum) are conveniences.
5. **Inside loops.** Expansion inside a loop body is allowed, which lifts the contract's no-expansion-in-cycle rule. Each visit re-expands, and expansion, member, and Gather identities are scoped to the visit path.
6. **Groups over expansions** follow §4.7, including fail-fast over a dynamic population.

## 5. Topology and admission

### 5.1 Dependency graph

There is one edge `P → C` for every fact source `P` that `C` names in any of these:
- `input` and `stdin` (including optional inputs);
- `when` and `again` atoms;
- `state.initial` and `state.previous`;
- an expansion site's `collection`;
- a Gather's `expansion`;
- a group's `members`.

Exhaustion facts are virtual nodes placed downstream of every producer named in their loop's `again`. A group result is a node downstream of its members.

The acyclic skeleton removes back-edge dependencies (§4.4). Every frontier and dominance computation uses it.

### 5.2 Frontier and anchor, per alternative

For a Summon `C`, take each alternative `A` of its `when`, or the single implicit alternative "inputs resolved".
- **Requirements of `A`.** These are the producers named by `A`'s atoms, plus `C`'s non-optional inputs.
- **Frontier of `A`.** The requirements whose nodes are not strict ancestors of another requirement's node in the skeleton.
- **Admission.** `C` is admitted by `A` in scope `S` when all of these hold:
  - `A`'s frontier facts are settled in `S`;
  - `A`'s atoms hold;
  - every non-optional requirement resolves (§5.3).
- **Anchor.** The settled frontier facts are the admission's anchor.

For a loop entry's later visits, the same applies to the alternatives of `again`, with `previous` sources added to the requirements (§4.4).

**Examples.**

| Summon | Alternative | Frontier |
| --- | --- | --- |
| `implement` | `test_shards: fail` | the `test_shards` group result |
| `implement` | `tally: changes` | `tally` |
| `escalate` | `exhausted implement` | the exhaustion node |
| `review` (§2.3) | `tally: approved` | `tally` |
| `split` | `test_shards: pass` | the group result |

`review`'s `implement.work` and `plan.draft` are upstream of `tally`, so they resolve through history.

### 5.3 Input resolution through history

The **anchor history** is the recorded chain of `AdmissionDecision` anchors behind the anchor facts. A requirement on producer `P` resolves as follows:
- **`P` in the same loop as the anchor:** to `P`'s Activation in the anchor's visit only. It never falls back to an earlier visit. That would be stale: escalate reading a cancelled shard's report from the previous attempt was revision 1's defect. Earlier visits are reached only through `state.previous`.
- **`P` in an enclosing loop, or at root:** to `P`'s Activation in the nearest enclosing visit on the anchor's path.
- **`P` in an inner or earlier sibling loop:** to `P`'s Activation in the inner loop's exiting visit on the anchor history. That is the visit whose fact the history passes through, such as the `plan` visit that said `ready`.
- **Loop entry at visit n>1:** the anchor is in visit n−1, so requirements on loop members resolve in visit n−1. That is how `implement` receives the previous attempt's reports and `tally.requested`.
- **Joins.** Where the anchor spans several producers, all their histories must meet at one cohort fact. A requirement resolves within that cohort.
- **No match, or not unique.** Validation refuses a requirement whose resolution could be non-unique, such as a template slot read from outside its expansion (§4.8). If no Activation exists at runtime, a non-optional requirement is unsatisfied (§6), and an optional one is absent.

The selected facts, and explicit absences, are pinned in `ResolvedInputSet` at authorization. No value is carried on an edge record.

### 5.4 Records

- **`AdmissionDecision`** (new) replaces producer-owned `RouteDecision`.
  - **Key:** `(continuation, consumer, scope path, unordered anchor fact IDs)`.
  - **Body:** the matched alternative.
  - **Transaction:** it is admitted once per key, in the same transaction that creates the Activation and, where relevant, the `LoopVisit`. A same-key claim with a different body is a divergent claim, handled as today.
- **Re-keyed families.** The landed families typed on route decisions or obligations are re-keyed on `AdmissionDecision`:
  - `LoopVisit.back_edge_decision` (`crates/giwri-engine/src/loop_visit_record.rs:161,398`);
  - an Activation's origin (`provenance.rs:1057-1107`);
  - input-resolution projections (`input_resolution.rs:267`);
  - `TerminalOccurrence` path tokens (`terminal_occurrence_record.rs:55-77`).
- **`EdgeObligation`** is removed. `report`'s live frontier is derived (§6).
- **`JoinDecision`** becomes an `AdmissionDecision` whose anchor spans several producers.
- **New fact records:** `GroupResult`, `GroupStop`, and `Exhaustion`.
- **`skipped`** means only that a continuation-only Summon was not admitted on an exhausted visit. Its detail is `exhausted`. `upstream_not_activated` is retired, because a never-admitted Summon has no Activation.

## 6. Quiescence and terminal outcomes

**Claims.** A settled fact is **claimed** when any `AdmissionDecision`, in its own scope or any enclosing scope, anchors on it, or when an exhaustion, group result, or Gather consumes it. Exit consumers' admissions live in the parent scope, and they count.

**Potential claimants.** These are known statically from §5.1: every Summon, expansion site, Gather, group, and loop entry naming the producer.

**Final.** A fact is final-unclaimed in `S` once every potential claimant is impossible. A claimant is impossible when:
- its atoms are false on settled facts;
- a non-optional requirement is final-absent;
- or no Activation that could supply a missing frontier fact remains unsettled or admissible in `S` or a nested scope.

That is computable over the finite unrolled graph. Ambiguous Wakings keep the question open.

**The live frontier is derived, not stored.** With `EdgeObligation` removed, nothing records "this successor is owed". `report` therefore computes the frontier from facts, with the same computation the scheduler runs at every step. Each potential claimant is classified as one of:
- **active:** admitted, and queued or running;
- **waiting:** some frontier facts have settled and others are still possible;
- **blocked:** only an ambiguous Waking keeps it open;
- **closed:** impossible.

A run is finished when nothing is active, waiting, or blocked. A derived frontier cannot drift from the facts. If it ever proves slow, a cache may be added later, as an explicitly non-authoritative projection that can always be rebuilt (owner decision 2026-11-07).

**Terminal outcomes.**
- A resolved fact that ends final-unclaimed is a `success` leaf.
- A failure that ends final-unclaimed is a `failure` leaf.
- An exhaustion that ends final-unclaimed is an `exhausted` leaf.
- A cancelled member is never a leaf: its group result is.

**Inferred unsatisfied-input outcome.** This is recorded only when the result of a missing requirement's producer is *itself* final-unclaimed. Example: *"`b` ended `execution_failed`. `d` required `b.file`. No Summon handles this outcome."*
- It is not recorded when the producer's result was handled. So `review` records nothing on a `tally: changes` round, because `implement`'s `again` claimed it.
- It is not recorded for D on a repaired run.

Outcome counting otherwise follows the contract (`bounded-recurrence-v1-contract.md:160`): a claimed failure is not terminal, a handled exhaustion is not terminal, and joined paths count once.

## 7. Guardrails

### 7.1 Exclusivity by enumeration

Every gate, Summon or group, has a finite outcome set, and a group outcome is a function of its members' outcomes. For each set of claimants that must be exclusive, validation enumerates the joint outcome space of the facts their alternatives name. Exhaustion facts are included. The claimants must be exclusive when they are any of these:
- the alternatives of one predicate;
- a loop's `again` versus every exit claimant;
- the claimants of a continuation.

They are exclusive when no assignment satisfies two at once. The space is bounded by a documented limit; a larger space is refused.

### 7.2 Gate-anchored loops

These are located refusals:
1. **`again` is gated.** A loop's `again` alternatives name only outcomes of gates that are members of the loop, possibly through a group or a Gather-based gate.
2. **Exits are gated.** A Summon outside loop `L` that can reach a continuation, meaning a parent back-edge dependency or a later sibling loop's entry, must be anchored on one of these:
   - a gate outcome of `L` that excludes every `again` alternative (§7.1);
   - an outcome-specific slot of such an outcome;
   - `L`'s exhaustion.

   **Side branches** that reach no continuation, such as per-visit trackers or audit spurs, are unrestricted: they run once per visit by design. Revision 1 banned them by mistake.

   Example refusal: *"`review` can reach `prep`'s `again` but would trigger on every `implement` visit, because its frontier `implement.work` resolves on every attempt. Anchor it on a gate outcome that excludes `implement`'s `again`."*
3. **Groups.** No predicate names an individual group member (§4.7). Non-optional reads of member artifacts are legal only under `{ all = "<outcome>" }` group outcomes. A `tolerate` without a complementary `"completed"` or threshold outcome is reported (§7.4).

### 7.3 Computed-graph view

`giwri graph` (or `why --successors`) renders, from the computed topology:
- each producer's claimants, grouped by outcome;
- loops, groups, and expansions.

`why` for an Activation names its `AdmissionDecision`, the matched alternative, its anchor, and each resolved or absent input.

### 7.4 Satisfiability and coverage

- **Refused.** A non-optional requirement that is unsatisfiable on every path, a `when` that no combination of declared outcomes and dispositions satisfies, and an `evidence-from` outside the failure dispositions that carry evidence (`docs/authored-surface-schema.md:369`).
- **Reported by `giwri check`, not refused.**
  - Every declared outcome no claimant handles. These end as default terminal outcomes.
  - Failure dispositions with no handler. Their terminal outcomes and diagnostics are listed. For example: "`unit_tests` exit 2 is `execution_failed`, which stops `test_shards`, which then answers `fail`. A crash and an answer therefore take the same continuation." That lets the author decide whether `stop-on` should include crashes.

## 8. Comprehension notes from review round 1

Revision 2 changes the syntax wherever the newcomer misread it.
- **`again` is top-level beside `when`,** not hidden inside `max_visits`.
- **Cohort evaluation is now syntax,** a group, not a comment.
- **"Which visit does an input mean"** is a stated rule (§5.3), and the specimens annotate it.
- **The specimens state** nested restart and what `report` receives on exhaustion. Retries carry their reasons as optional inputs.

**Still open for documentation:**
- `state.X` versus slot `X` is legitimate in the self-updating case, but confusable. The specimens comment it, and authoring guidance should recommend comments or distinct names.
- `binding`, `access`, `env`, and `key` are landed vocabulary that a glossary must cover.

## 9. Migration

There is no public release, and the parser is latest-only, so there is no compatibility layer.

- **Grammar.**
  - Remove `route` and `policy`.
  - Add `when` (with the §4.3 keys), `again`, `outcomes`, `optional`, the `<producer>.disposition` source, `[ritual.group.*]`, and Gather `member-outcome` (parsed now, executed with Expansion/Gather).
  - Bump the authored schema.
- **Domain and sandbox.** Add `cancelled` (§4.7), the `outcome_unmatched` and `group_outcome_unmatched` detail codes, and the outcome on resolutions. Add the helper-protocol stop request.
- **Ritual crate.**
  - Replace `derive_edges` and `effective_policies` with the §5.1 dependency graph.
  - Add DNF normalization, per-alternative frontiers, the enumeration checks, and gate-anchored loop checks.
  - Classify continuation-only Summons and validate groups.
- **Engine.**
  - Add consumer-side admission over settled facts, with `AdmissionDecision`, `GroupResult`, `GroupStop`, and `Exhaustion`.
  - Re-key the §5.4 families.
  - Read slots on claimed nonzero exits.
  - Put outcomes in reuse witnesses.
  - Make recovery consult `GroupStop`.
  - Implement optional-input absence in `ResolvedInputSet`.
- **Command line.** Change `why`, `report`, and `resume` to render admissions, anchors, alternatives, groups, and absences, and add `giwri graph`.
- **Docs.**
  - Supersede `docs/control-execution-semantics.md` (producer-side activation, §286), `docs/typed-value-flow-design.md` §65, and the contract's route, join, obligation, cancellation, and nonzero-slot paragraphs.
  - Update `docs/authored-surface-schema.md`. Its template-input rule is updated when Expansion lands.
- **Examples and fixtures.** Migrate every Ritual, and the landed recurrence and exhaustion tests.
- **Order.** This plan lands first. The recurrence redesign is restated on it. Expansion/Gather runtime follows separately against §4.8.

## 10. Relationship to the recurrence plan

Pull control, declared back edges, and gates remove or reshape the recurrence plan's third-review findings:
- rule-4 circularity, value references, and the `RouteDecision` exhaustion conflict are gone;
- the single continuation token is guaranteed by §7.1–§7.2;
- ancestry resolution is replaced by §5.3;
- side-branch scope and quiescence are covered by §5.3 and §6.

The recurrence plan keeps:
- its state and iteration surface and reserved names;
- path identity;
- the loop forest;
- admission by visit;
- budgets and ceilings.

Its specimens are superseded by §2.2–§2.3 here.

## 11. Open questions

1. ~~**Live frontier without `EdgeObligation`.**~~ Resolved 2026-11-07: it is derived on demand. A cache, if ever needed, is non-authoritative (§6).
2. **Coverage strictness.** Should an unclaimed declared outcome of a loop's gate be refused rather than reported?
3. **Publish under pull.** Confirm that effect attempts and `publish_ambiguous` need nothing from producer routing.
4. **Grace period.** What is the stop-request grace period, and is it per Runtime or per group?
5. ~~**Quorum.**~~ Resolved 2026-11-07: monotone count and fraction thresholds (`at-least`, `at-most`, and fail-fast `tolerate`) join the group vocabulary, with fractions taken against the full membership. Anything richer is a gate Summon (§4.7).

## 12. Non-goals

- Cross-producer alternatives that are not exclusive, cross-cohort joins, and parallel sibling loops.
- An expression language in `when` or outcome selectors beyond the landed comparison vocabulary.
- Runtime Expansion/Gather in this plan. Only its contract is in scope (§4.8).
- Dynamic graph expansion beyond Expansion sites. The topology is static and computed at validation.
- Compatibility with push-era Rituals.

## 13. Reference fixtures (before implementation)

1. **Repair** (§2.1). Cover:
   - D on success;
   - C on `contract_failed`/`slot_missing`, receiving the exact A that B consumed, `b.disposition`, and an absent optional `evidence-from`;
   - the unhandled-crash terminal outcome and its message.
2. **Acyclic parity.** Migrated acyclic fixtures admit exactly today's Activations.
3. **Fan-out without enumeration.** Three consumers of one artifact run in parallel; the producer declares nothing.
4. **Join cohort.** A structured fork-join resolves within one cohort. A cross-cohort join is refused.
5. **Review loop** (§2.2). Cover:
   - visit n+1 waiting for `fold.plan`;
   - exhaustion recorded at `decide`'s settlement, with `fold` not admitted;
   - `report` receiving the final reviewed plan;
   - the §7.2 refusal when `report`'s `when` is removed.
6. **Feature loop** (§2.3), excluding the fan-out until Expansion lands. Use the §2.3 scripted round, with a group-based gate standing in for `tally`. Cover:
   - nested restart with fresh budgets;
   - same-visit resolution (no stale reports);
   - optional retry inputs present and absent;
   - `escalate` on implementation exhaustion;
   - outer exhaustion as a terminal outcome.
7. **Quiescence.** A claimant made impossible late produces its terminal outcome only then. No spurious unsatisfied-input outcome appears on handled rounds.
8. **Crash and resume.** Cover each point: before an `AdmissionDecision`, after it, mid-join, and after a `GroupStop`, where pending and launched members settle `cancelled` and nothing is replayed.
9. **Guardrail diagnostics.** Cover:
   - each §7 refusal and coverage report, located and naming facts;
   - the toy-loop refusal;
   - a predicate naming a group member;
   - an `any` over independent parallel producers;
   - an unbounded enumeration.
10. **Declared outcomes.** Cover:
    - exit 1 gives `resolved`/`fail`, with slots read;
    - exit 2 gives `execution_failed`;
    - an unmatched `value` gives `contract_failed`/`outcome_unmatched`;
    - a missing outcome-specific slot gives `contract_failed`;
    - a stdout-selected outcome behaves like a file-selected one;
    - exact reuse substitutes the outcome with its slots;
    - overlapping selectors are refused.
11. **Stateless retry.** An `ok`/`retry` gate with `again` on its own outcome.
12. **Groups without fail-fast.** Three focus-area reviewers all run. The `{ all = "approve" }` and `{ any = "changes" }` outcomes are evaluated once. A member crash gives `group_outcome_unmatched`.
13. **Fail-fast group.** Cover:
    - a slow e2e suite stopped mid-run, and a queued one never started, both `cancelled`;
    - no partial artifact;
    - `test_shards: fail` regardless of which member triggered or which got cancelled, across permutations;
    - concurrent stops writing identical `GroupStop` records;
    - network-capable and Publish members refused.
14. **Expansion contract** (when Expansion lands). Cover:
    - templates admitted only by their site;
    - template inputs resolved through the member anchor;
    - outside reads of template slots refused;
    - the schema-2 Gather with outcomes and `cancelled`;
    - re-expansion per loop visit.
15. **Thresholds.** Cover:
    - three reviewers with `at-least 2 approve` versus `at-most 1`, including one reviewer crashing;
    - a 100-member expansion with `tolerate = "2%"`, where 2 failures give `completed` and a 3rd gives `stopped`, identically across completion permutations;
    - fractions computed against full membership when members are cancelled or never started;
    - exact rational boundaries, for example 3 members at 66% and 67%;
    - refusal of overlapping thresholds, and a report of non-exhaustive ones.

For every fixture, assert `AdmissionDecision` anchors and alternatives, `ResolvedInputSet` identities and absences, `LoopVisit` paths, group results, and terminal outcomes. Vary completion order, and assert identical admissions.

## 14. Review protocol

1. **Comprehension.** Give the §2 samples, with no plan, to a fresh reader to explain. Compare against revision 1's comprehension findings (§8).
2. **Blind code review.** Run a blind code-grounded review of §§4–7 against the landed scheduler, records, runtime, and contract.
3. **Re-review every fold,** per the fold rule.

## 15. Change log

- **2026-11-07, revision 1.** Owner decisions, folded in sequence:
  - pull-based control;
  - the gate model: declared outcomes, frontier triggers, gate-anchored loops, `max_visits.again`;
  - parallel gates and fan-out, with agent gates as ordinary processes;
  - fail-fast concurrency groups with the `cancelled` disposition.
- **2026-11-07, review round 1.** A comprehension review of the samples and a blind code review: 4 Major, 7 Moderate, and 9 Minor findings, plus about 25 comprehension notes.
- **2026-11-07, revision 2 (owner decisions plus all findings).**
  - **Owner decisions.**
    - Fail-fast groups are composite gates. Consumers see only the group outcome, which is lintable.
    - Expansion/Gather is designed for here and implemented later, with a §4.8 contract.
    - Optional inputs are added.
  - **Review fixes.**
    - Per-alternative (DNF) frontiers, with exhaustion as a virtual node. This fixes the frontier dropping the test-failure continuation.
    - Same-visit input resolution, with no stale fallback.
    - Exhaustion is decided at `again`'s anchor, and continuation-only Summons are skipped. This fixes the wasted `fold` and the double-counted leaves.
    - Claims count from enclosing scopes, and unsatisfied-input outcomes are recorded only for unclaimed producers.
    - `<producer>.disposition` replaces the `evidence-from` misuse.
    - Exit outcomes are recorded in resolutions and reuse, superseding the nonzero-slot rule.
    - The stop path goes through a helper-protocol request, with `GroupStop`-aware recovery, an order-free `GroupStop` body, and effect-capable members refused.
    - The `when` keys are `producer`/`value`, avoiding the landed `source`.
    - The `attempt` wording is corrected.
    - The side-branch ban is narrowed to continuation-reaching Summons.
    - The record re-keying is listed.
    - The frozen GatherPopulation schema is respected through a schema 2.
  - **Comprehension fixes.**
    - `again` is a top-level key.
    - Cohorts are syntax.
    - The specimens are completed: entries, arguments, comments, and retry context.
- **2026-11-07, thresholds and live frontier (owner).** Groups gain monotone count and fraction thresholds (`at-least`, `at-most`, fail-fast `tolerate`, `"completed"`). Fractions are taken against the full membership. The live frontier is derived on demand rather than stored. These folds are unreviewed.
