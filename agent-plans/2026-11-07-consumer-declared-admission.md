# Plan: consumer-declared admission and bounded recurrence (pull-based control)

**Date:** 2026-11-07
**Status:** Authorized; implementation in progress (owner authorized phases 1–9 on 2026-11-08)
**Revision:** 8.7 (semantics frozen under §10 item 0.5h). Revision 3 merged `agent-plans/2026-10-10-recurrence-input-dataflow-redesign.md` into this plan and folded in review round 2. Revisions 4–6 folded in the reference-model spike's findings F1–F11, N1–N6, and R1–R6; revision 6 replaced per-Activation *attachment* with a single computed scope (§5.2). Revision 7 folded in S1–S5, and 7.1 corrected its template rule. Revision 8 folds in review round 3 and two owner decisions: inputs resolve by one bounded causal walk, with previous-visit reads from any loop member and no marker; and §3.1 states the execution model plainly (§16). Revision 8.1 makes the walk return the causally latest fact (owner decision) and folds the spike's U1–U5. Revision 8.2 folds V1–V4, applying the same owner decision to every in-loop read (V3). Revision 8.3 folds W1–W5 and defines once when a producer is upstream of a reader in its visit. Revision 8.4 folds X1 and freezes the semantics (owner decision 2026-11-08; see §10 item 0.5h). Revision 8.5 folds review round 4 under that rule: record ownership for lineage recovery (Y1, Major), stop-check atomicity (Y3), and wording in §3.1 and §2 (§16). Revisions 8.6 and 8.7 fold spike-checked Major stop-order and crash-safe settlement corrections (§4.8, §16). Implementation of phases 1–9 is **authorized** (owner, 2026-11-08). The spike (`agent-plans/2026-11-07-admission-reference-model-spike.md`, phase 0 of §10) is authorized.
**Scope:** Replace GIWRI's producer-routed (push) control model with consumer-declared admission (pull), and restate bounded recurrence on top of it.

**2026-11-12 architecture amendment (after revision 8.7):** The validated [conditional outcome-set and causal-eligibility design](../docs/conditional-outcomes-and-causal-eligibility.md) changes the planned 0.6 semantics: resolved Summons may produce a **set** of ritual-authored outcome labels, and consumers may declare **current-occurrence conditional required inputs** with negative eligibility proofs. Earlier singular/mutually-exclusive outcome and ordinary-optional-input assertions in this plan are superseded where they disagree with that amendment. The reference model is green, but selector rules, durable encodings, and the listed cross-feature cases are **not yet schema-frozen**; keep the remainder of revision 8.7's commitments unless explicitly superseded.

**2026-11-26 cohort amendment:** [Set-valued cohort outcomes](2026-11-26-set-valued-cohort-outcomes.md) brings cohort gates in line with that model: a resolved cohort reports every declared outcome that holds, overlap is accepted, no outcome holding resolves with an empty set, member-result criteria name dispositions with typed `{ disposition = … }` atoms, and `"empty"` is renamed `"vacuous"`. §2.4 and §4.7–§4.9 are amended in place.
- A Summon declares its outputs, its inputs, and the conditions under which it runs. The scheduler computes the execution graph from those declarations.
- Loops are declared at their entry. They carry engine-selected state and iteration inputs, nest, run in sequence, and exhaust into routable facts.
- Parallel results are consumed through **cohort gates**: concurrency groups and Gathers. Both share one count-outcome vocabulary.

**Consumes:**
- the landed recurrence slice: `LoopVisit`, the `max_visits` ceiling, exhaustion, and `carry`/`visit.*`;
- the landed control records: `RouteDecision`, `EdgeObligation`, and `JoinDecision`;
- `docs/bounded-recurrence-v1-contract.md`;
- the Expansion/Gather authored surface (`docs/authored-surface-schema.md:424-448`) and the frozen GatherPopulation schema 1 (`docs/gather-population-record-encoding.md`).

**Unblocks:** the runtime Expansion/Gather plan, which must meet §4.9. It also unblocks real production Rituals: the feature loop of §2.3.

**Does not implement:**
- runtime Expansion/Gather (its contract only, §4.9);
- parallel sibling loops;
- Publish changes beyond §12 Q3;
- a cached live frontier.

The deliberate supersessions are listed in §8.

## 1. Decision

> **A Summon never names its consumers.** It records facts: artifacts in the CAS, one terminal disposition with its detail, and a finite **set of declared semantic outcomes** on a resolved Activation. Every Summon declares what it needs (`input`, `stdin`) and when it runs (`when`, and `again` for a loop entry). Whether a Summon runs is a deterministic function of recorded facts.

The owner decided this on 2026-11-07, after comparing push and pull directly. The owner recalls pull as the original intent of the comparative analysis.

**Provenance.**
- The comparative research adopted Bazel/Nix-style declared inputs for data (`docs/workflow-tooling-failure-matrix-research.md:94-129`, "ADAPT").
- The control layer was nevertheless built push-based (`docs/typed-value-flow-design.md:65`, `docs/control-execution-semantics.md:286`).
- Three reviews of the recurrence plan traced most of their defects to that mismatch: a binding was both a pull data requirement and a push-routed edge.

**Why pull fits GIWRI.**
- **Uniform causality.** Data and control share one causal model: every admission and every input resolves against recorded immutable facts.
- **Idempotent admission.** Admission is a pure function of facts. Any coordinator computes the same answer, so admission is idempotent by key and needs no producer-side decision about successors. That matches the preference for decentralized operation and idempotent merge.
- **Locality.** Adding a repair Summon, a tracker, or a second reviewer never edits the producer. Fan-out and parallel paths fall out of the dependency graph.

**What push did better, and how pull keeps it.**
- **A classification in one place.** Kept by a resolved classifier's declared outcome set, which consumers independently query (§4.2).
- **Immediate "nothing handles this".** Kept by quiescence and default terminal outcomes (§6).
- **"What runs after B".** Kept by the computed-graph view (§7.4).

**The recurrence invariant is unchanged** (from the merged recurrence plan):

> Every process-visible value is delivered by one declared input binding that resolves to one exact immutable value and authoritative causal origin before the Waking is authorized.

## 2. Examples first

Every specimen is illustrative. No parser change has been made.

### 2.1 Repair on a bad artifact

```toml
giwri_schema = "0.6.0"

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
# B records `file` (or not) and one disposition. It names no successor.

[ritual.summon.d]
command = ["scripts/use"]
input = [{ from = "b.file", target = "/in/file.json", access = "read" }]
# No `when`: D runs once `b.file` has resolved.

[ritual.summon.c]
command = ["scripts/repair"]
# Two alternatives over one producer's settled result, so they are exclusive.
when = { any = [
  { producer = "b", disposition = "contract_failed", detail = { code = "slot_missing", slot = "file" } },
  { producer = "b", disposition = "contract_failed", detail = { code = "slot_kind_mismatch", slot = "file" } },
] }
input = [
  { from = "a.context", target = "/in/context", access = "read" },          # the A that B consumed
  { from = "b.disposition", target = "/in/b-result.json", access = "read" }, # B's recorded result
]
# C declares no slots. Its success ends that path as a `success` leaf, and B's failure is handled.
```

- **D** runs when `b.file` exists. **C** runs when B finished without a valid one. B names neither.
- **`a.context` in C** resolves to the A Activation that B consumed (§5.4), never "the latest A".
- **`b.disposition`** is B's recorded result as a json fact: disposition, detail, and outcome (§4.1). It is not a slot B wrote.
- **Unhandled crash.** If B crashes (`execution_failed`), neither C nor D can run. D is closed, not waiting. The path ends in a `failure` leaf for B, annotated with the gap (§6): *"`b` ended `execution_failed`. `d` required `b.file`. No Summon handles this outcome."*

### 2.2 The review loop

```toml
giwri_schema = "0.6.0"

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

[ritual.summon.review]                 # loop entry
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
# Visit 1 runs when its inputs resolve: here `prepare.plan`, through `initial`.
# Visit n+1 runs when `again` held on visit n AND visit n's `fold.plan` exists (§4.4).
again = { producer = "decide", outcome = "revise" }
# `review.state.plan` is the plan this visit RECEIVES. It is not an output of `review`.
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
# Continuation-only (§4.4): its output feeds only the next visit, so it is
# not admitted on the final visit, even when `decide` says `revise`.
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
  # The plan the deciding visit reviewed. On exhaustion, the final visit's plan.
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

| Step | Round 1 (`revise`) | Round 2 (`done`) |
| --- | --- | --- |
| `review` receives `review.state.plan` | `prepare.plan` (`initial`) | round 1's `fold.plan` (`previous`) |
| `summarize` ∥ `check`, then `decide` | run; `decide: revise` | run; `decide: done` |
| `fold` | runs on round 1's plan and assessment | not admitted (`decide: done`) |
| `review` round 2 | admitted when round 1's `fold.plan` resolves | — |
| `report` | — | receives round 2's reviewed plan and assessment |

**Exhaustion.** Suppose round `max_rounds` ends with `decide: revise`.
- The scheduler records the exhaustion fact when `decide` settles. That is the **decision point** (§4.4).
- `report` claims the exhaustion fact. It receives the final visit's plan, and an assessment whose verdict is `revise`.
- `fold` is continuation-only, so it is not admitted, and no Waking is wasted.

**If `check` crashes.** `decide` can never be admitted. `check` is a `failure` leaf, and `summarize`'s stranded summary is a `blocked` leaf. The loop does not count as a success (§6).

### 2.3 The feature loop

This is the owner's design-and-implement loop, with every decision made by a gate.
- **Planning** loops until an agent says the plan is ready.
- **Implementation** must pass three test suites, run as one fail-fast group. An agent then splits the change into reviewable groups. Those fan out to one review agent each, and the Gather over the reviews is itself the gate.
- **The outer loop** restarts at `prep` when the final review asks for another feature round.
- **Nested restart.** Every inner loop restarts at visit 1 with a fresh budget in each outer round. Its retry inputs start absent again (§4.4).

```toml
giwri_schema = "0.6.0"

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
[ritual.summon.prep]                   # outer loop entry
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

# ── Planning loop (nested in each feature round) ─────────────────────
[ritual.summon.plan]                   # inner loop entry
command = ["agents/plan"]
max_visits = { from = "invocation.plan_rounds" }
again = { producer = "plan_check", outcome = "revise" }
# `plan.state.draft` is the draft this visit starts from; `plan.draft` is the one it writes.
state.draft = { kind = "tree", initial = "prep.brief", previous = "plan.draft" }
input = [
  { from = "plan.state.draft", target = "/in/draft", access = "read" },
  # `plan_check` runs after `plan`, so this is the previous planning visit's
  # notes (§5.4): why this visit revises. Absent on visit 1 of every feature round.
  { from = "plan_check.notes", target = "/in/last-check.md", access = "read", optional = true },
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

# ── Implementation loop (nested in each feature round) ───────────────
[ritual.summon.implement]              # inner loop entry
command = ["agents/implement"]
max_visits = { from = "invocation.impl_rounds" }
# Visit 1: planning said ready, or planning ran out of rounds (then `plan.draft` is the last draft).
when = { any = [{ producer = "plan_check", outcome = "ready" }, { exhausted = "plan" }] }
# Later visits: the tests failed, or the code reviews asked for changes.
again = { any = [{ producer = "test_shards", outcome = "fail" }, { producer = "code_review_results", outcome = "changes" }] }
# Each feature round re-implements from the captured project. Carrying work
# across feature rounds would be a `prep` state.
state.work = { kind = "tree", initial = "project.capture", previous = "implement.work" }
input = [
  { from = "implement.state.work", target = "/in/work", access = "read" },
  { from = "plan.draft", target = "/in/plan", access = "read" },
  # Why this visit is a retry. These producers run after `implement`, so each
  # resolves to the most recent such fact in this feature round (§5.4): usually
  # the previous visit's, an earlier visit's if the previous one did not produce
  # it, and absent on visit 1.
  { from = "test_shards.disposition", target = "/in/last-tests.json", access = "read", optional = true },
  { from = "unit_tests.report", target = "/in/last-unit.txt", access = "read", optional = true },
  { from = "integration_tests.report", target = "/in/last-integration.txt", access = "read", optional = true },
  { from = "e2e_tests.report", target = "/in/last-e2e.txt", access = "read", optional = true },
  { from = "code_review_results.population", target = "/in/last-reviews", access = "read", optional = true },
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

# A cohort gate with execution control. Consumers see only the group's outcome,
# so cancellation timing never changes what is admitted next (§4.8).
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }] }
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

# Dynamic fan-out. Expansion/Gather runtime is a later plan; this is the
# control-flow contract it must honour (§4.9).
[ritual.expansion.code_reviews]
template = "code_review"
collection = "split.groups"
key = "group_id"                       # the item field that gives each member a stable identity

[ritual.summon.code_review]            # template: its `expansion.item` input marks it as one
command = ["agents/code-review"]
input = [
  { from = "expansion.item", target = "/in/group.json", access = "read" },
  { from = "implement.work", target = "/in/work", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "json", shape = { type = "object", fields = { approve = { type = "boolean" } } } }
outcomes.approve = { value = "notes.approve", eq = true }
outcomes.changes = { value = "notes.approve", eq = false }

# A cohort gate with an artifact. All reviews run to completion.
[ritual.gather.code_review_results]
expansion = "code_reviews"
member-slot = "notes"
slots.population = { kind = "collection" }
outcomes.approved = { all = "approve" }                         # false when `split` emits no groups
outcomes.changes = { fewer-than = "100%", of = "approve" }      # a crashed review, or none, counts as not approving

# ── Outer gate ───────────────────────────────────────────────────────
[ritual.summon.review]                 # agent gate: "is the feature acceptable?"
command = ["agents/review"]
when = { producer = "code_review_results", outcome = "approved" }
input = [
  { from = "code_review_results.population", target = "/in/reviews", access = "read" },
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
  # The latest of each in this feature round (§5.4): the final visit's if it
  # ran there, or an earlier visit's if the final one never ran it. A latest
  # run that did not write the slot gives nothing.
  { from = "implement.work", target = "/in/work", access = "read" },
  { from = "test_shards.disposition", target = "/in/tests.json", access = "read" },
  { from = "unit_tests.report", target = "/in/unit.txt", access = "read", optional = true },
  { from = "integration_tests.report", target = "/in/integration.txt", access = "read", optional = true },
  { from = "e2e_tests.report", target = "/in/e2e.txt", access = "read", optional = true },
  { from = "code_review_results.population", target = "/in/reviews", access = "read", optional = true },
]
# Outer exhaustion (`prep` out of feature rounds) is handled by nothing, so it
# ends as an `exhausted` leaf.
```

| Question | Answered by | Consumed by |
| --- | --- | --- |
| Is the plan ready? | `plan_check` (agent) | `plan`'s `again` (revise); `implement`'s visit 1 (ready) |
| Do the tests pass? | `test_shards` group: three deterministic suites, fail-fast | `split` (pass); `implement`'s `again` (fail) |
| How should the change be reviewed? | `split` (agent; emits a collection, not a gate) | `code_reviews` expansion |
| Does this group look right? | `code_review` (agent, one per group) | `code_review_results` Gather |
| Did every review approve? | `code_review_results` (Gather with count outcomes) | `review` (approved); `implement`'s `again` (changes) |
| Is the feature acceptable? | `review` (agent) | `deliver` (accept); `prep`'s `again` (revise) |

**One feature round, scripted.**

| Event | What runs |
| --- | --- |
| Feature round 1 | `prep#1` |
| Planning: revise once | `prep#1/plan#1` (no notes) → `plan_check: revise` → `plan#2` (receives `plan#1`'s notes) → `plan_check: ready` |
| Implementation attempt 1: integration fails | Fail-fast cancels the other suites, and `test_shards: fail` |
| Attempt 2: one review requests changes | Receives attempt 1's `test_shards.disposition` and whichever suite reports exist (§4.8). All suites pass, `split` makes three groups, and one review says `changes`, so `code_review_results: changes` |
| Attempt 3: all approve | Receives attempt 2's reports and review population. Suites pass, and all reviews approve |
| Outer review | `review: accept` → `deliver` |
| A second feature round, had `review` said `revise` | `prep#2`. Then `prep#2/plan#1`, with no notes, a fresh budget, and `initial` re-selected from `prep#2`'s brief |

### 2.4 Cohort gates: quorum and thresholds

A static group, without fail-fast, that tolerates dissent:

```toml
[ritual.group.reviewers]
members = ["security_review", "perf_review", "api_review"]
outcomes.approve = { at-least = 2, of = "approve" }
outcomes.changes = { fewer-than = 2, of = "approve" }   # a crashed reviewer is simply not counted as approving
outcomes.broken = { any = { disposition = ["execution_failed", "contract_failed"] } }   # co-holds with either
```

Outcomes may overlap: a crashed reviewer beside one approval gives `{changes, broken}`, and beside two approvals `{approve, broken}`. A consumer that must not proceed past a crash keys on `broken`; one that only needs the verdict ignores it.

A fail-fast group over a dynamic population that tolerates flaky shards:

```toml
[ritual.group.shards]
members = ["shard_runs"]               # one expansion site, e.g. 100 shards
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }], tolerate = "2%" }
outcomes.pass = { at-least = "98%", of = "pass" }
outcomes.fail = "stopped"
# 100 shards: two `stop-on` results are tolerated, and the third stops the group.
# A shard ending `input_conflicted` is neither: with no stop and fewer than 98
# passes, no declared outcome holds, so the group resolves with an empty outcome
# set; consumers of `pass` and `fail` are both excluded, and `giwri check` reports the gap.
```

A Gather quorum, with no execution control:

```toml
[ritual.gather.votes]
expansion = "voters"
member-slot = "ballot"
slots.population = { kind = "collection" }
outcomes.accept = { at-least = "75%", of = "yes" }
outcomes.reject = { fewer-than = "75%", of = "yes" }    # complementary for every population size, including 0
outcomes.broken = { any = { disposition = ["execution_failed", "contract_failed"] } }
outcomes.none = "vacuous"                               # n = 0; holds beside `reject`
```

| Members | Outcome set |
| --- | --- |
| 4 × `yes` | `{accept}` |
| 3 × `yes`, 1 × `no` | `{accept}` |
| 2 × `yes`, 1 × `no`, 1 × `execution_failed` | `{reject, broken}` |
| 3 × `yes`, 1 × `execution_failed` | `{accept, broken}` |
| none | `{none, reject}` |

### 2.5 A coding agent that corrects its own work

A member in the middle of a loop reads the previous attempt's code and the reviewer's note on it. Nothing marks those inputs: `code` runs before `review` in every visit, so "the most recent `review.notes` before me" is the previous attempt's (§5.4).

```toml
[ritual.summon.attempt]                # loop entry: one attempt per visit
command = ["scripts/prepare-attempt"]
max_visits = { from = "invocation.attempts" }
when = { producer = "plan_check", outcome = "ready" }
again = { producer = "review", outcome = "changes" }
input = [{ from = "plan.draft", target = "/in/plan", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.context = { path = "/out/context", kind = "tree" }

[ritual.summon.code]                   # coding agent, a non-entry member
command = ["agents/code"]
input = [
  { from = "attempt.context", target = "/in/context", access = "read" },        # this attempt's
  { from = "code.work", target = "/in/last-work", access = "read", optional = true },            # previous attempt's code
  { from = "review.notes", target = "/in/last-review.md", access = "read", optional = true },    # and its review
  { from = "attempt.iteration.number", env = "ATTEMPT" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }

[ritual.summon.review]                 # agent gate
command = ["agents/review"]
input = [{ from = "code.work", target = "/in/work", access = "read" }]   # this attempt's code
binding = [{ kind = "create", path = "/out/" }]
slots.verdict = { path = "/out/verdict.json", kind = "json", shape = { type = "object", fields = { ok = { type = "boolean" } } } }
slots.notes = { path = "/out/notes.md", kind = "file" }
outcomes.done = { value = "verdict.ok", eq = true }
outcomes.changes = { value = "verdict.ok", eq = false }
```

`review` reading `code.work` gets this attempt's code, because `code#n` ran before it. `code` reading `code.work` gets attempt n−1's, because `code#n` has not happened before itself. Both previous-attempt inputs are absent on attempt 1, so they must be optional.

**Most recent, not necessarily previous.** Suppose a variant of this Ritual adds a test gate before `review`, with `again` also taken on a test failure. If attempt 2's tests fail, `review#2` never runs, and attempt 3's `code` receives attempt 2's code and **attempt 1's** review notes: the most recent review there is. That is the walk's rule, chosen by the owner over "previous visit or nothing". `why` and the recorded `ResolvedInputSet` show which attempt each input came from. A `.disposition` read resolves by the same walk, so it does not tell the reader which attempt the notes describe; a reviewer that needs this should write the attempt number (`attempt.iteration.number`) into its notes.

**Memory across rounds goes in `state`.** If this loop is nested in an outer feature loop, attempt 1 of each feature round starts with nothing from the last round: the walk never leaves the current feature round. To keep the work across feature rounds, declare it on the outer entry:

```toml
[ritual.summon.prep]                   # outer entry
state.work = { kind = "tree", initial = "project.capture", previous = "code.work" }   # survives feature rounds
# … and `code` reads `prep.state.work` as its starting point.
```

## 3. Facts

A settled Activation records:
- the **artifacts** it resolved into the CAS, one per declared slot it produced and validated;
- exactly one **disposition** with its **detail**. The dispositions are `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `abandoned`, `skipped`, `publish_ambiguous`, and the new `cancelled` (§4.8). §5.5 retires `skipped`'s admission use;
- for a `resolved` Activation of a gate, exactly one declared **outcome** (§4.2).

An admitted loop-entry Activation also has its **state** slots and **iteration** values, selected by the engine at admission (§4.4).

The scheduler records:
- `LoopVisit` and `Exhaustion` facts (§4.4);
- `GroupResult` and `GroupStop` facts (§4.8). A Gather's cohort outcome is part of its resolution (§4.9);
- `AdmissionDecision`s (§5.5).

Facts are immutable. A Summon writes nothing about successors.

### 3.1 The execution model in brief

This is the whole model in plain terms. The rest of the plan makes each sentence precise.

1. **Summons record facts.** A Summon runs a process, and the engine records what it produced: artifacts in the CAS, one disposition, and (when resolved) a possibly empty set of ritual-authored outcome labels. A Summon never names who uses its results.
2. **Consumers declare what they need.** Each Summon lists its inputs, and optionally a `when` condition over other Summons' outcome-set membership or dispositions. Conditional required inputs may additionally depend on a completed classifier's labels, binding only to producers of the same occurrence. With no `when`, it runs as soon as its required inputs exist. One exception: a Summon whose results only the loop's *next* visit uses, such as `fold` in §2.2, runs only when the loop will go round again (§4.4, "continuation-only").
3. **The scheduler admits whatever is ready.** It repeatedly asks, of every Summon: are its conditions now true on recorded facts? If so, it admits it, exactly once for that place in the run. Because this is a pure function of facts, any coordinator gets the same answer.
4. **Loops are visits.** A loop entry declares a budget (`max_visits`) and when to go round again (`again`). Each time round is a **visit**, and a nested loop's visits live inside one visit of its parent, giving paths like `prep#2/plan#1`. An inner loop starts again at visit 1, with a fresh budget, in every visit of its parent.
   - **Members.** A loop's members are its entry and every Summon on a dependency path from the entry to what its `again` reads. Summons that only consume the loop's result, such as `report`, `escalate`, or §2.3's outer `review`, are outside it. `giwri graph` shows each loop's members.
   - **Your round** is the current visit of the loop enclosing your own loop, or the whole run at top level. It contains every visit of your own loop so far.
5. **Inputs are the most recent fact before you, within your round.** An input from Summon `P` resolves by walking back through what caused this Summon, and taking the latest `P` found (§5.4). "Before you" is causal, never wall-clock: `P` is before you only if you depend on it, directly or through others. If that latest `P` did not write the slot you read, for example because it failed, the input is absent; the walk does not fall back to an older `P`. In practice:
   - a Summon you depend on in the same visit gives this visit's fact, when it ran in this visit;
   - for an **ordinary historical/optional causal-latest read**, a Summon later in the loop, a parallel sibling you do not depend on, the reader itself, or one this visit did not admit, may give the most recent earlier visit's fact (usually the previous visit's), and nothing on visit 1; a **current-occurrence guarded input** is different and must stop at the current visit's proven non-selection;
   - a Summon before the loop gives the same fact on every visit;
   - a Summon inside a loop that has finished gives its latest fact from that loop: the finishing visit's if that visit ran it.

   The walk never goes back past the start of the reader's own round, so nothing leaks from an earlier outer round. A Summon in an inner loop therefore never sees an earlier visit of the outer loop; that value is declared as outer `state`.
6. **`state` is declared memory.** A loop entry's `state` gives every visit a value, including visit 1 through `initial`. Declared on an outer loop, it carries a value across an inner loop's restarts. Anything that must survive a round is declared there, never inherited by accident.
7. **Leaving a loop takes a decision.** A loop's `again` and its exits must be gates' answers, or its exhaustion, so a loop continues or ends exactly once per visit. Running out of budget records an `Exhaustion` fact that a Summon can handle.
8. **Parallel results are judged together.** Concurrency groups and Gathers count their members' results with one shared vocabulary (`all`, `any`, `at-least`, `fewer-than`), and consumers see only the group's answer. A fail-fast group stops its remaining members once its tolerance is exceeded.
9. **The run ends when nothing more can happen.** Every result that nothing consumed becomes a leaf: `success`, `failure`, `blocked` (stranded by a failure elsewhere), or `exhausted`. Nothing is waited for once it has become impossible.

## 4. Authored surface

### 4.1 Inputs

The landed spelling of `input` and `stdin` is unchanged. `from` names a source. Each input has one delivery: `target` with `access`, or `env`.

- **A non-optional `from`** is satisfiable only by a resolved artifact. For `.disposition` it is satisfied by a settled result. It is a requirement of every admission alternative (§5.3).
- **`optional = true`** makes an input deliverable only if its source exists.
  - **Resolution.** It resolves like any other input (§5.4). If no matching fact exists there, it is **absent**: no file is materialized at `target`, and no variable is set for `env`. Absence is recorded in `ResolvedInputSet` as an explicit absent source.
  - **Never awaited.** An optional input is never part of a frontier.
  - **Decided at the anchor.** For each admission alternative, consider every reachable state that satisfies it (§7.1). In each, if the producer is **upstream in the reader's visit** (§4.4), it must already have its final record (§4.8) there, or be impossible to admit there (V3). A producer that is not upstream, such as a downstream one, is never in this visit's history, so the check does not apply to it (W1). When the walk passes into earlier visits, they are final: §4.4 checks that at the admission of each visit. Validation refuses the input otherwise. This is a guard, not a determinism requirement: the walk is causal and would skip a producer still running, but the reader would then silently get an earlier visit's fact while this visit's was about to exist (W5).
    - The rule holds when the producer is an ancestor-or-self of a frontier fact.
    - It also holds when the alternative excludes the producer, as for an input from the review Gather under `test_shards: fail`.
    - Previous-visit inputs (§4.4) use this same rule, at the admission of the visit they are read in. Revision 3 tested them at the decision point instead, which refused deterministic inputs (F7).
  - **Timing-dependent inputs.** An input is timing-dependent when, in some reachable state that satisfies the alternative, its producer can be cancelled (§4.8). Such an input must be optional, and `giwri check` lists it. This test uses the reachable states rather than syntax, so it is exact for restricted result alphabets (F11).
- **`<producer>.disposition`** is a reserved, engine-projected fact source, not a slot the producer wrote. Historical records used the JSON shape `{ disposition, outcome, detail }`. A planned 0.6 resolved result must expose a versioned canonical **`outcomes` set** alongside singular `disposition` and `detail`; the exact versioned JSON member layout is not yet frozen. For a group/Gather it exposes the authoritative cohort result (§4.7).
- **`evidence-from`** keeps its landed meaning: the retained candidate of a slot after `execution_failed` or `contract_failed` (`docs/authored-surface-schema.md:369`). With `optional = true` it is easy to author, because it is absent when no candidate was retained.
- **`expansion.item`** is a reserved source, legal only in an expansion template (§4.9).

**Conditional inputs (planned 0.6).** In addition to unconditional and ordinary optional inputs, the author may declare a *current-occurrence conditional required source*: a completed classifier and a named label determine whether a source from this visit is required. On positive selection, the current producer must supply the required value (or the consumer waits/blocks); on negative selection, the input is pinned explicitly `Absent` with the exact classifier fact as its proof. **Never search prior visits for a guarded source.** Failure to obtain an authoritative completed classifier does not prove exclusion. The spike builder `require_if(...)` is illustrative only; final TOML field names are not frozen. See [the detailed 0.6 contract](../docs/conditional-outcomes-and-causal-eligibility.md).

### 4.2 Declared outcomes (Summon classification)

**Disposition is an engine-defined singular terminal fact. Outcomes are an unordered set of ritual-authored semantic labels**, available only on an authoritatively `resolved` Activation (including an exact-compatible substituted resolution). A completed classifier may hold several labels simultaneously, or no labels. A failed, conflicted, pending, or never-admitted Activation does **not** supply a negative/empty outcome set. Summons remain semantically generic; only the Ritual author knows what a label means.

The reference model uses `out_set(&["auth_changed", "api_changed"], &["flags"])`, but that Rust builder is **not** the final TOML grammar. The intended selector grammar still draws from exit status or declared structured JSON values. Each applicable predicate contributes a label; predicates are not pairwise exclusive by default. Canonical labels are sorted and deduplicated. Downstream `outcome = "auth_changed"` checks set membership, not equality to one global selected outcome.

**Candidate terminal-classifier amendment:** revision 8.7's singleton interpretation is superseded for 0.6 by the [candidate classifier protocol](../docs/conditional-admission-record-freeze.md): normal exit zero may successfully resolve to an empty label set after common required slots validate; nonzero exits require an explicit matching exit selector; value predicates require exit zero and unconditionally required common selector slots; overlapping matches accumulate every label and the union of their slot obligations. Missing common/selected slots are `contract_failed`, never a way to drop just one label. This behavior still needs **real-binary** proof before freezing the grammar or resolution record. A failed classifier never supplies `outcomes = []`.

**Outcome-specific slots.** A required slot may be conditional on a named outcome, but several outcomes can co-hold. Validation must establish the union of all requirements of every true label, while preserving shared-slot obligations. Neither the previous "exactly one selector" rule nor a first-match choice is valid for this design. The exact all-matching classification and contract-failure order is an open focused conformance task (§12 and [the amendment](../docs/conditional-outcomes-and-causal-eligibility.md)).

**Exact reuse.** The current Activation receives a current-run `ActivationResolution` with the verified outcome set and declared slot values. The reuse key/decision must bind the pinned selector contract and validate evidence from the reused source; equal output bytes alone cannot prove equivalent classifications. Historical singleton resolutions remain readable through their versioned schema; new records need one canonical set, not two competing fields.

**Groups and Gathers.** Their existing count-outcome semantics remain unchanged provisionally. Counting a member that carries multiple labels must count the *member once*, not one vote per matching label; this is a pending reference-model proof, not an accepted silent change to cohort encodings.

### 4.3 `when`, the admission condition

`when` is a predicate over settled facts; `outcome` atoms test membership in a resolved producer's outcome **set**. Its keys replace the landed route-predicate spellings, whose `source` meant a value path (`crates/giwri-grammar/src/route_rule.rs:177-190`):

| Atom | Holds over |
| --- | --- |
| `{ producer = "<p>", outcome = "<name>" }` | membership of one ritual-authored label in a successfully resolved producer's outcome set. |
| `{ value = "<p>.<slot>.<field…>", <comparison> }` | a resolved json artifact. It implies that artifact is required. |
| `{ producer = "<p>", disposition = "<d>", detail = {…} }` | a disposition and its detail, mainly failures. `detail` uses the landed `RouteDetail` form: `code`, plus that code's evidence field. |
| `{ producer = "<p>", disposition = "<d>" }` | a settled disposition alone. Landed route grammar requires one of `source`, `detail`, or `attempt` beside a disposition (`route_rule.rs:177-183`); `when` allows it bare, which is what `after` (§4.6) needs. |
| `{ producer = "<p>", disposition = "<d>", attempt = {…} }` | the governing physical outcome (exit code, signal, timeout), with today's restrictions (`crates/giwri-grammar/src/route_attempt.rs`). |
| `{ exhausted = "<loop entry>" }` | an `Exhaustion` fact. |
| `{ all = [...] }` | conjunction. |
| `{ any = [...] }` | disjunction. |

**Normal form.** Every `when` and `again` is normalized to disjunctive normal form. Each disjunct, a conjunction of atoms, is an **alternative** with its own frontier and anchor (§5.3).

**Membership and exclusivity.** A single predicate combining several outcome labels from the **same completed producer occurrence** is evaluated as one atomic membership test against that immutable outcome set; multiple true labels do not create competing alternatives. The spike normalizes `any` of same-producer outcome atoms to `OutcomeAny`. Alternatives involving **independent producers** still require pairwise exclusion on reachable states (§7.1) unless a future explicit deterministic join contract replaces it. A Summon admits once per scope visit and its `AdmissionDecision` records a canonical evidence basis. Non-exclusive same-producer labels alone do not imply multiple Activations.

**Cohorts are consumed through cohort gates.** No predicate names an individual member of a group or an expansion (§4.8, §4.9). An `any` over several independent parallel producers is refused: its alternatives would not be exclusive, and the result would depend on arrival. Declare a group instead.

**When is `when` needed?** Only when the trigger is a decision rather than data. With no `when`, a Summon runs once its non-optional inputs resolve (§4.6).

### 4.4 Loops

#### Declaring a loop

A **loop entry** declares its budget and its continuation as two top-level keys. It may also declare state.

```toml
max_visits = { from = "invocation.<budget>" }   # an invocation argument, 1..=100, frozen per GraphInstance
again = <predicate>                               # when the loop runs another visit
state.<name> = { kind = "…", shape = …, initial = "<source>", previous = "<member>.<slot>" }
```

- **Back-edge dependencies.** The entry's back-edge dependencies are:
  - its `again` atoms;
  - its `state.*.previous` sources;
  - the loop's **previous-visit inputs**: inputs, of *any* member, that the walk (§5.4) *may* resolve to an earlier visit. They are classified statically, with no marker, by one non-iterative construction (U3):
    1. Build the **required skeleton** from every dependency except optional inputs and the entry's `again` and `previous`: unconditional non-optional inputs, `when` atoms, `state.initial`, and the cohort and expansion edges. For a *conditional required* input, the classifier predicate producer is an unconditional skeleton dependency but the selected source producer is a dynamic requirement **only if its label holds in the current occurrence**; it is never classified as an ordinary previous-visit back-edge. It must be acyclic; a cycle of required reads with no loop to close it is refused, located. When making one read of the cycle optional would let a loop close it, the refusal says so (V4; see the located messages below).
    2. Compute loops and members (§5.2) on it, with `again` and `previous` as the back-edge dependencies.
    3. **Definitions.** A loop visit **holds** `M` when `M` is a member of that loop, or `M`'s computed scope (§5.2) is inside it, as for a side branch. A producer `P` is **upstream in `M`'s visit** when `P` is in a loop whose visit holds `M`, and `P` is a required-skeleton ancestor of `M`. An optional input of `M` from `P`, where `P` is in a loop whose visit holds `M`, is a **previous-visit input** when `P` is not upstream in `M`'s visit, or when, in some reachable state satisfying some admission alternative of `M` (§7.1), `P` is impossible in `M`'s visit (V3, W2, W3). It belongs to the innermost such loop. "Some reachable state" matters: in `transitive_bypass`, `m` requires `k`, and `k` runs on `p` *or* `g: fail`, so only some states satisfying `m` skip `p`.
    4. That loop must be `M`'s innermost loop or a loop nested inside it. If it encloses `M`'s innermost loop, every earlier visit of it lies outside `M`'s round, so the read is refused as undeliverable (V1).

    This has exactly one answer. Revision 8's fixpoint did not settle on §2.3 and §2.5, and solved exactly it had two answers for natural shapes, such as §2.5 with `review` also reading `attempt.context`. Previous-visit inputs must be optional anyway, so excluding optional inputs from the skeleton loses nothing.
- **The acyclic skeleton.** Removing every entry's back-edge dependencies from the dependency graph (§5.1) must leave a DAG. That DAG is the acyclic skeleton. A cycle that is not closed by a loop's back-edge dependencies is refused, whatever its other edges are. So two Summons that read each other outside any common loop are refused, and no Summon can read a later sibling loop.
- **Members.** A loop's **members** are the entry and every node on a skeleton path from the entry to one of its back-edge dependencies. When a nested loop's entry is a member, all of that loop's members are members too (§5.2).
- **A `max_visits` without back-edge dependencies** is refused. So are back-edge dependencies on a Summon without `max_visits`.

#### State and iteration

These come from the merged recurrence plan, §3 and §6.3 rules 5–10.
- **`<entry>.state.<name>`** is an **engine-selected input slot** of the entry. It is available from the entry's admission, and the entry does not write it.
  - **Visit 1** selects `initial`. That is an invocation value, `project.capture` (the whole captured tree), or a resolved slot of a non-member that is an ancestor of the entry in the skeleton, such as a lead-in Summon or an enclosing-loop member. A slot `initial` is a requirement of visit 1 (§5.3).
  - **Visit n>1** selects `previous`: an output slot of a member, from visit n−1 within the same parent visit.
  - **Provenance.** The state's provenance names the selected source fact, never the entry.
  - **Kind and shape.** It is type-checked against `kind`. For `kind = "json"`, `shape` is the effective shape, and `initial` and `previous` must each refine it (`validate_refinement`). A json state without `shape` cannot be delivered by `env`. `shape` on a non-json state is refused.
  - **`previous` must be resolved on continuation.** Its producer must be admitted under every `again` alternative, and must resolve before visit n+1 can be admitted. If it fails, visit n+1 is never admitted, and the failure is a leaf (§6).
- **`<entry>.iteration.number`** and **`<entry>.iteration.max_visits`** are engine-produced `json(integer)` values.
  - `max_visits` has the shape of the budget argument.
  - `number` is `integer { min = 1, max = M }`, where `M` is that argument's declared maximum. Today `visit.number` is hard-coded as `1..=100` (`crates/giwri-ritual/src/typed_control.rs:827-830`).
- **What `state` is for.** A previous-visit read needs nothing declared (§5.4). `state` is for two things the walk deliberately does not give you:
  - a value on *every* visit, including visit 1, through `initial`;
  - memory that survives an inner loop's restart. The walk never leaves the reader's own round, so a value that must carry from one round of an outer loop to the next is declared as state on that outer loop's entry, for example `prep.state.work` in §2.5.
- **Who may read them.** `<L>.state.*` and `<L>.iteration.*` may be read by `L`'s members, by Summons in loops nested in `L`, and by Summons that resolve `L` through history (§5.4). Each read resolves to one visit of `L` by the rules of §5.4.

#### Admission by visit

- **Visit 1** within one parent visit `A` (or the root) is admitted like any Summon: by its `when` and its non-optional inputs. These form its **lead-in**.
  - A lead-in may be a chain, such as `fetch → normalize → prepare → review`, or several branches. Several lead-in requirements AND-join (owner decision 2026-11-07).
  - The entry need not be a Ritual entry.
  - Previous-visit inputs are absent on visit 1, and `again` is not consulted.
- **Visit n+1** within `A` is admitted when an `again` alternative held on visit n, at its decision point, and visit n was not final. It also needs visit n's `previous` sources to have resolved.
  - Lead-in facts are not re-consulted. Lead-in inputs read by later visits resolve to the same facts (§5.4).
- **The decision point** of an `again` alternative is the settlement of its *atoms'* frontier in visit n. That is `decide`'s settlement in §2.2, not `fold`'s.
  - **On a final visit,** if an `again` alternative holds there, the scheduler records `Exhaustion(L, visit)` instead of a continuation.
  - **Exclusivity.** `again`'s alternatives are pairwise exclusive (§7.1), so at most one decision point fires per visit.
  - **Producers inside nested loops.** A `previous` source or a previous-visit input may name a producer `P` inside a loop nested in `E`'s loop. Visit n then holds one `P` per inner visit, and the lookup descends through each inner loop by its exiting visit, which is the walk of §5.4 applied inside visit n (F5). An `again` atom may name such a producer only when its fact lifts to `E`'s loop (§5.2, §7.2 rule 1).
- **A lead-in that never completes** leaves visit 1 unadmitted. No `LoopVisit` is minted, and no loop member is visited.
  - The lead-in facts that did resolve are `blocked` leaves (§6).
  - `report` shows them, and `why` names the failed requirement.
  - `first_loop_visit` returning nothing is a normal outcome, not `LoopVisitUnavailable` (`crates/giwri-engine/src/scheduler.rs:1166`).
- **Resume** replays lead-in Activations from registered facts once per continuation lineage, scoped to the parent visit. It never re-runs them to admit a later visit.

#### Exhaustion and continuation-only Summons

- **Exhaustion is a fact.** `Exhaustion(L, final visit)` is claimable by `{ exhausted = "L" }`, and readers resolve the final visit through it (§5.4). A handled exhaustion is not terminal. An unhandled one is an `exhausted` leaf (§6).
- **Continuation-only Summons.** A **continuation-only** Summon is a member whose facts are consumed only by back-edge dependencies of its loop's entry, possibly through other continuation-only Summons. `fold` is one. Validation identifies them statically.
  - If its anchor is at or after the decision point, its normalized predicate gains the conjunct "a continuation follows": some `again` alternative held at this visit's decision point, and the visit is not final.
    - So it is admitted neither on an exhausted visit nor on a visit that exits.
    - A `fold` without `when` therefore no longer runs on `done` visits. Revision 3's conjunct, "not exhausted", allowed that (F10).
    - The conjunct is a function of facts, so there is no ordering race. Within a scheduler step, `Exhaustion` facts are recorded before admissions are evaluated (§5.3).
  - If its anchor precedes the decision point, it runs on the final visit too, and `giwri check` reports the wasted Waking.

#### Previous-visit inputs

An input of any loop member that the walk may resolve to an earlier visit (§5.4), as classified above. §2.5's coding agent is the motivating case: `code` reads the previous attempt's `code.work` and `review.notes`.
- It resolves, by the walk, to the **most recent** fact of the producer in the reader's round: this visit's if the producer ran upstream of the reader in it; otherwise visit n−1's if that visit ran it; otherwise the latest earlier visit's (owner decision, U1, applied to every in-loop read in V3). If the latest run did not write the slot, the input is absent; it does not fall back to an older run (Y4, as the reference model does). It is absent on visit 1, including after a nested restart, when no earlier visit of the round produced it. It never reaches an earlier visit of a loop enclosing the reader's innermost loop.
- **Bypassed producers (V3).** `m` with `when = { any = [ "p resolved", "g: fail" ] }` reading `p.out` optionally, where `p` needs `g: pass`, gets this visit's `p` after `g: pass`, and the most recent earlier visit's `p` after `g: fail`. That is the walk, not a special case. The recorded resolution kind (§5.4) shows which happened. `giwri graph` marks the input as previous-visit.
- **An outer loop's earlier visit is out of reach (V1).** An inner-loop member cannot read an outer-loop member's fact from an earlier outer visit, because the walk stops at the start of the inner loop's round. Validation refuses the read (step 4 above) and points to `state`: declare `oe.state.notes` with an `initial` (for visit 1) and `previous = og.notes`, and read that.
- It must be `optional = true`, because visit 1 has nothing to find. A value needed on every visit is a `state` with an `initial`.
- It is decided when visit n is admitted (the rule of §4.1): by then the producer has its final record in visit n−1, or can never be admitted there, and earlier visits are already final. So which visit's fact is the most recent never depends on timing.
  - Under `test_shards: fail`, the Gather is never admitted, because `split` requires `test_shards: pass`.
  - A `fold` output settles after the decision point but before visit n's admission (`fold.plan`), so it is accepted (F7).
  - A producer that is never an ancestor of the reader's history, such as a side branch, is refused. The walk would never find it, in any visit, so the input could never be delivered as written (U5).
- If the producer is inside a loop nested in that loop, the lookup descends by exiting visits (F5).
- **Located messages.** Validation names the input and the reason, for example:
  - *"`ritual.summon.code.input[3]`: `audit` is a side branch of loop `attempt`, never upstream of `code`, so this input could never be delivered. Read it after the loop, or make `audit` a member."*
  - *"`ritual.summon.ic.input[1]`: `og.notes` is in loop `oe`, which encloses `ic`'s loop `ie`. `ie` starts afresh in each `oe` visit, so an earlier `oe` visit is never reachable. Declare `oe.state.notes` with an `initial` and `previous = og.notes`, and read that."* (V1)
  - *"`ritual.summon.code.input[2]`: `review.notes` is downstream of `code` in loop `attempt`, so this required read is a cycle. Make it `optional = true` to read the most recent earlier attempt's (absent on attempt 1), or use `state` with an `initial`."* This message comes from the required-skeleton cycle refusal (step 1), which recognizes that the read closes through loop `attempt` once it is optional (V4). `giwri graph` and the topology document (§7.4) mark every previous-visit input.

#### Forest, nesting, budgets

- **Loops form a proper forest.** Any two loops are disjoint, or one is strictly inside the other. A Summon heads at most one loop.
- **Siblings must be sequential.** Two loops with the same parent must be ordered in the skeleton. Parallel sibling loops are a non-goal (§13).
- **Nesting.** Inner loops restart at visit 1, with a fresh budget and absent previous-visit inputs, in each visit of their parent.
  - Identity is a path: `prep#2/implement#1` (§5.5).
  - `initial` is re-selected in each parent visit. `plan.state.draft` takes the current `prep` visit's brief.
- **Budgets and the work ceiling.**
  - Each loop's budget is its own `max_visits` argument, constrained to `1..=100`, and applies afresh within each parent visit.
  - A Summon's worst-case Activation count uses each budget argument's declared maximum. Expansions multiply by the static fan-out ceiling.
    - A node counts the product of the budgets of its computed scope and every loop enclosing it (§5.2).
    - An exit consumer like `report` or `escalate` lifts out of the loop it exits, so it counts once per parent visit (N4). A side branch's scope is the loop it reads from, so it counts at that loop's budget (F2). `esc` anchored on an inner `Exhaustion` lifts only to `outer`, so it counts at `outer`'s budget (R1).
  - Validation refuses a Ritual whose summed worst case exceeds a documented GraphInstance Activation ceiling. It also refuses nesting deeper than a documented limit. Both constants are chosen in phase 5 and recorded in the contract.

#### Stateless retry and exact reuse

`outcomes = { ok = { exit = 0 }, retry = { exit = 75 } }` plus `again = { producer = "<self>", outcome = "retry" }` needs no `state`.

**Exact reuse.** A member whose outcome feeds its own loop's `again` may declare `reuse = "exact"` only if some input varies by visit: `<entry>.iteration.number`, a `state` slot, or a previous-visit input whose producer is admitted under every `again` alternative, so each continuing visit reads a fresh fact. A previous-visit input from a conditionally admitted producer does not count, because under U1 it can repeat the same fact across visits (V2).
- **"Feeds"** means: some Summon named in the loop's `again` depends on the member within the loop, through any dependency: an `again` atom, a `when` atom, or a data read, transitively (W4, X1). Data reads count because a deterministic gate, such as a test runner, re-judging byte-identical replayed artifacts returns the same outcome, which is the lock-in this rule prevents. For example, `job` with `reuse = "exact"` read by gate `g` with `again = { producer = "g", outcome = "retry" }` is refused unless `job` reads a varying input.
- Otherwise every visit has the same reuse key (`crates/giwri-engine/src/reuse_key.rs:1-10`). Visit 1's `retry` would be replayed until exhaustion.
- With a varying input, identical reuse means the inputs really were identical. Replaying the outcome is then correct, and the budget bounds it.

### 4.5 Reference grammar

This is the merged recurrence plan's §6.3 rules 8–10, unchanged in substance.
- **Three-component references are syntactic.** A value source with three or more components whose second component is `state` or `iteration` is a state or iteration reference. The exception is a first component of `invocation` or `project`, both already reserved producer names (`crates/giwri-grammar/src/ritual.rs:1700`).
  - Any fourth or later component is a json field projection.
  - `invocation.state.x` stays field `x` of an argument named `state`.
- **Validation** refuses a state or iteration reference whose first component is not a loop entry.
- **Reserved slot names:** `state`, `iteration`, and `disposition`, for every slot-declaring producer.
- **Reserved producer names:** `expansion` (§4.9) joins `invocation` and `project`. `visit` is no longer reserved.
- **The `state.` segment is required.** `review.state.transcript` and `review.transcript` stay distinct, so a self-updating state may share a name with the slot that feeds it.
- **A state slot is an input slot.** No Waking writes it, and it is not a `slots.*` declaration. Its selected source fact appears in `ResolvedInputSet`, Waking provenance, `why`, and reuse explanation.
- **Parse sites.**
  - `input.from`, `stdin.from`, and `when` `value` paths accept state and iteration references.
  - `max_visits.from` accepts only invocation sources.
  - `initial` and `previous` refuse state and iteration references.
  - `publish.from` and expansion `collection` refuse them in this slice.

### 4.6 Defaults, sugar, removals

- **Default `when`.** With no `when`, a Summon runs once its non-optional requirements have resolved, anchored on their frontier (§5.3). For an acyclic graph that is today's default-policy behaviour.
- **`after = ["x"]`** remains as sugar for `when = { producer = "x", disposition = "resolved" }`.
- **Removed:**
  - `route`, `policy`, and `RouteRule` targets;
  - the reserved `otherwise`;
  - `carry`, `first`/`next`, and `visit.*` (`crates/giwri-grammar/src/vocabulary/ritual_document.rs:321-328`);
  - the expansion site's `item` key (§4.9);
  - Gather `member-outcome`: schema 2 always projects outcomes (§4.9);
  - the `RouteTargetHasNoDerivedEdge` and "routed only on `resolved`" checks, which become the §7.3 satisfiability checks.
- **Unchanged:** slots and shapes, and the Capture and Publish boundaries.

**Multi-label cohort semantics (planned 0.6).** A resolved cohort member may carry multiple authored labels, but represents **one occurrence** and casts at most one vote for a criterion whose authored-label set it intersects. Failed and cancelled member occurrences remain in the frozen population denominator. Standalone multi-label and stop-order specimens now exist; the final typed count-selector spelling and versioned Group/Gather records are **not frozen**. Preserve historical scalar and schema-2 Gather decoding; do not treat the standalone evaluator as proof that production cohort execution has been migrated.

### 4.7 Count outcomes: one vocabulary for cohort gates

Concurrency groups (§4.8) and Gathers (§4.9) are **cohort gates**. Both decide over a cohort of member results with the same vocabulary, the same evaluation rule, and the same validation. They differ only in what else they do:

| | Concurrency group | Gather |
| --- | --- | --- |
| Members | static Summons, or one expansion site (fail-fast only) | one expansion site |
| Execution control | optional `fail-fast`: stops and cancels members | none: every member runs to completion |
| Artifact | none | `slots.population` |
| Extra outcome forms | `"stopped"` (only with `fail-fast`) | none |
| Result record | `GroupResult` | the Gather's resolution (schema 2) |

**Member results (0.6 amendment; set-valued cohorts, 2026-11-26).** Each member occurrence is counted once by its settled record after retries. A resolved member supplies disposition `resolved` plus its **set** of authored labels (possibly empty); any other member supplies exactly one **engine disposition**: `execution_failed`, `contract_failed`, `input_conflicted`, `publish_ambiguous`, or `cancelled`. The full frozen membership, including failed and cancelled members, determines the denominator.

**Criteria.** `of`, `all`, `any`, and `stop-on` take a **criterion**: one atom, or a list mixing both kinds of atom. A member satisfies a criterion when any atom matches, and is counted at most once per criterion however many of its labels match.

| Atom | Spelling | Matches |
| --- | --- | --- |
| authored label | `"yes"` | the member resolved and its label set contains `yes` |
| disposition | `{ disposition = "execution_failed" }` or `{ disposition = ["execution_failed", "contract_failed"] }` | the member's one disposition is a named one |

```toml
outcomes.accept = { at-least = "75%", of = "yes" }
outcomes.reject = { fewer-than = "75%", of = "yes" }
outcomes.broken = { any = { disposition = ["execution_failed", "contract_failed"] } }
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }] }
```

- The disposition spelling matches the `when` predicate form (`{ producer = "b", disposition = "contract_failed" }`). `{ disposition = "resolved" }` counts every resolved member regardless of its labels.
- **Disposition spellings are reserved.** No outcome, on a Summon or a cohort, may be named `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `publish_ambiguous`, `abandoned`, `skipped`, or `cancelled`; the list is the domain `Disposition` enum. A bare name in a criterion is therefore always an authored label, and a bare disposition spelling there is refused with a hint to write `{ disposition = … }`. An unknown name inside `{ disposition = … }` is refused.
- **`{ disposition = "cancelled" }` is refused** in count criteria and `stop-on`, where it can never hold: members are cancelled only after a stop, after which count forms are not evaluated and the stop has already fired. A consumer recovers from a stop through the group's `"stopped"` outcome (§4.8).
- A bare label in a criterion that no member can produce is refused (`UnproducibleCohortLabel`).

**Outcome forms.** n is the frozen membership; count is the number of members satisfying the criterion.

| Form | Holds when |
| --- | --- |
| `{ at-least = N, of = … }` | count ≥ N (N ≥ 1) |
| `{ at-least = "P%", of = … }` | **n > 0** and count ≥ P·n/100 (P > 0) |
| `{ fewer-than = N, of = … }` | count < N (N ≥ 1) |
| `{ fewer-than = "P%", of = … }` | **n = 0** or count < P·n/100 (P > 0) |
| `{ all = … }` | sugar for `at-least = "100%"`: false at n = 0 |
| `{ any = … }` | sugar for `at-least = 1` |
| `"vacuous"` | n = 0 (renamed from `"empty"` on 2026-11-26; `"empty"` is refused with a hint, no alias) |
| `"stopped"` | the group's fail-fast stop fired. Groups only. |

- **Complements.** `at-least` and `fewer-than` with the same threshold and criterion are exact complements for every n, including 0. A percentage `at-least` implies at least one member, so a zero-member Gather is not approved by `all` or `at-least "P%"`; its rejection path fires.
- **Trivial thresholds are refused.** `at-least 0`, `at-least "0%"`, `fewer-than 0`, and `fewer-than "0%"` say nothing a plain dependency does not: a consumer that should run whenever the cohort finishes depends on it with no outcome condition.
- **Fractions count against the full membership** of the cohort occurrence (owner decision 2026-11-07), including members that were cancelled or never started. `n` is fixed when the occurrence starts: the static member count, or the recorded population size for an expansion. Comparisons use exact rational arithmetic, with no rounding.
  - Count forms are evaluated only when no stop fired, and members are cancelled only after a stop. So the "cancelled or never started" part matters only for `tolerate` (spike decision 10).

**Selection (set-valued, 2026-11-26).** A cohort occurrence settles once every member has its final record. Then:
- **If a stop fired,** the outcome set is `{stopped}` if `"stopped"` is declared, otherwise empty. Count forms are not evaluated, because cancelled members have no result.
- **Otherwise,** the outcome set is every declared count form that holds, plus `"vacuous"` when n = 0 and it is declared.
- The occurrence's disposition is `resolved` in both cases, **including when the set is empty**. This parallels a Summon's unclaimed exit 0: consumers waiting on any of its labels are proven excluded. The earlier `group_outcome_unmatched` and `gather_outcome_unmatched` contract failures are retired.
- Cohort labels are read exactly like a Summon's: `when = { producer = "votes", outcome = "broken" }` tests membership, and `any` over several labels of one cohort occurrence is one atomic predicate, so overlapping labels enable a consumer once.
- **Order-free result.** The cohort result body is `{ outcomes, n }`, with `outcomes` sorted and distinct. Nothing in it depends on completion order or on which members were cancelled.
  - Per-member results, counts, and stop triggers are provenance, derived on demand from the member records by `why` and `report`.
  - `<cohort>.disposition` delivers this body.
- **Monotone only.** Thresholds are monotone counts over complete results, or the monotone stop count. A rule such as "a majority of the members that finished" would depend on timing, and is not expressible. Anything richer, such as weighted votes, a single member's veto, or per-member rules, belongs in a gate Summon over a Gather.

**Validation, for every feasible n** (§7.1).
- The feasible range is the static member count, or 0 to the fan-out ceiling for an expansion, narrowed by the collection shape's declared bounds.
- **Overlap is accepted.** Cohort outcomes may co-hold; the exclusivity refusal of earlier revisions is withdrawn (2026-11-26). Revision 2's `at-most` stays removed.
- **Result alphabet.** The reachable-state analysis derives a cohort's result alphabet as the set of reachable **outcome sets** over every feasible n and member-result distribution, as it derives a Summon's label-set alphabet; consumer exclusivity and anchor checks then apply to cohort labels as they do to Summon labels. The sets are computed exactly by enumerating every distribution when that fits the analysis' distribution budget. Beyond it (large expansion populations) the analysis uses a sound over-approximation: every set of count-form labels that are pairwise able to co-hold, the empty set only when the outcomes are not provably exhaustive, and the exact n = 0 and stopped sets. It can only refuse more, never admit an unexamined state.
- **Coverage is reported, not refused,** and is advisory in the same sense as a Summon's unclaimed exit 0 (§7.3):
  - `cohort_coverage_gap` names a member-result distribution whose outcome set is empty: "no declared outcome holds, so the cohort resolves with no label";
  - `cohort_uncounted_result` is reported only when a gap exists: "a member ending `X` is named by no outcome or `stop-on`, so it only ever counts as a non-match".

### 4.8 Concurrency groups

A group is a declared cohort gate over parallel members. Consumers see only the group's outcome set. They may not predicate on individual members' outcomes or dispositions, and validation enforces this. In particular a consumer may not key on a member's `cancelled`, because which members are cancelled depends on timing; it recovers from a fail-fast stop through the group's outcome instead, `when = { producer = <group>, outcome = <label of "stopped"> }` (owner decision 2026-11-26).

```toml
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]   # Summons, or one expansion site
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }] }   # optional
outcomes.pass = { all = "pass" }
outcomes.fail = "stopped"
```

**Members.**
- Static members must share one admission: identical alternatives over identical anchors. No member may be an ancestor of another. So the members are admitted together, and n is fixed.
- A group whose member is an expansion site must declare `fail-fast`. Without it, decide on the population through the Gather's outcomes (§4.9), so that there is one place for that decision.
- Membership is declared on the group, so members need not know they are grouped.
- Groups share the producer namespace with Summons, expansion sites, and Gathers.

**Group result.** It is recorded once per **group occurrence**: the member Activations admitted under one anchor in one scope, such as one `implement` visit. A group occurrence is keyed by its members' common anchor, and `GroupResult` and `GroupStop` share that key.
- **Final records.** Each member has exactly one **final record**: its own settlement or `cancelled`.
- **When it is recorded.** The group result is recorded only once every member has its final record. That is true with or without fail-fast.

**Fail-fast.** It is opt-in, and the default is to run everything to completion. `stop-on` is a criterion (§4.7): authored labels and `{ disposition = … }` atoms, never `cancelled`. It has no implicit default.
- **Tolerance.** `tolerate = <N or "P%">` (default 0). The group stops when the count of `stop-on` results is **more than** N, or more than P·n/100.
  - At n = 100 and `"2%"`, the third stops it. At n = 50, the second does. At n = 10, the first does.
- **The stop.** The scheduler records `GroupStop` for the group occurrence. Its key is `(scope continuation, group, group occurrence)`, using the lineage's scope continuation (§5.5). Its body is that key plus its **owning continuation**, the continuation that wrote it, which places it in one lineage on recovery (§5.5, Y1). Any coordinator that observes the count exceeding the tolerance writes a record with the same causal key; record identities stay UUIDv7.
- **Members not started** get the final record `cancelled` without a Waking.
  - **Launch or cancel.** For a member that has not launched, "launch" and "cancel" are competing claims on that member's final-record key. A won launch claim reserves the key for the runner's terminal record, which is then the member's final record, not a second claim (R6). A won cancel claim is itself the final record.
  - **The launch claim is recorded at dispatch.** With parallel dispatch, the landed coordinator hands a member to a worker and returns; the worker realizes the Runtime and only then records the Waking (`crates/giwri-cli/src/awaken_command.rs:3716-3735`, `crates/giwri-engine/src/waking.rs:620-660`), outside the coordinator's lock. So the launch claim is a coordinator-recorded fact written *at dispatch*, inside the per-continuation serialization (contract `:152`). The worker checks a coordinator-owned stop flag for its group occurrence immediately before recording the Waking; if a stop has been recorded, it records nothing and reports a pre-launch cancellation, which the coordinator turns into the `cancelled` final record. **The check and the Waking admission are atomic with the stop:** one in-process mutex per group occurrence is held across "finalize `GroupStop` and set the flag" and across "check the flag and admit the Waking". Today `record_waking` admits in its own registry transaction on the worker thread (`crates/giwri-engine/src/exec_records/admission.rs:219-249`), so without the mutex a stop could finalize between the check and the admission, and a Waking the coordinator never stops would be recorded after `GroupStop` (Y3). Revision 7 assumed launch was already serialized (round 3, M2).
  - **Where the claims register.** Both claims register through that per-continuation serialization, one local writer per continuation, not a group-wide or global lock. So in normal operation they never race, and no divergent claim arises (R5).
  - **Merging independent coordinators.** Only when records written by separate coordinators for the same continuation are merged can both claims exist. That is the landed divergent-claim case, handled as today, which stops projection for reconciliation. Revision 4 said no ordering was needed at all, and revision 5 treated the race as routine; both were too strong (N2, R5). Automatic reconciliation of this specific conflict is §12 Q7.
- **Running members** are stopped through a new helper-protocol stop request: termination, a grace period (§12 Q4), then a forced kill.
  - Today the only stop is the SIGKILL deadline armed inside the sandbox (`crates/giwri-sandbox/src/linux_namespaces.rs:11-18`, `crates/giwri-threshold/src/process.rs:653`).
  - **Durable stop versus settlement (revisions 8.6–8.7).** A launched member's coordinator may admit a **member stop claim** after `GroupStop`; the runner may instead admit a **member settlement claim** after making its candidate output and settlement manifest durable in private staging. Both claims use the same arbitration key `(scope continuation, group, group occurrence, member Activation)` and record their writing continuation separately. They are distinct from the earlier launch claim: launch reserved the member's final-record key for its runner; this arbitration fixes whether that final record is the staged settlement or `cancelled`. The stop and settlement claims compete under the same per-continuation serialization and per-group-occurrence mutex. The first admitted claim in that lineage wins. A settlement claim admitted first fixes the member's own disposition and artifacts, even if its terminal record is not admitted until later; no stop claim is issued for that member. A stop claim admitted first makes the member `cancelled`, with no artifacts, even if the process physically exited before the claim, caught the later signal, or exited 0 with valid slots. The runner writes the cancelled final record; fenced recovery does so if the runner cannot. This replaces revision 8.5's physical-exit-versus-send ordering and revision 8.6's later terminal-record commit cut (§16).
  - **Private staging and publication.** Before a settlement claim, stage every candidate output and the data needed to reconstruct the exact final record group in a private area outside the logical CAS. Durably flush the staged files, manifest, and required directories; the manifest binds the arbitration key, Waking, stable final record IDs, and candidate identities. Unclaimed staging is not authoritative. Only after the settlement claim wins may the runner preserve its staged values into the CAS and atomically admit the final WakingResult and fate records. A stop claim that wins first discards the staging and writes `cancelled`; partial output from that member never reaches the CAS. Recovery with a winning settlement claim must validate the staging and finish the same publication and record admission idempotently, never change that winner to cancellation. Missing or corrupt post-claim staging leaves an integrity failure held for repair; it does not authorize a different final result. A mutex alone cannot provide this guarantee across a crash. The landed slot-observation path preserves candidates before admitting the terminal record and must be changed before this path is enabled.
  - **Delivery follows the claim.** Admit the winning stop claim before sending its helper stop request. A blocked or partial send does not undo the claim. The coordinator retries delivery idempotently while the runner can still receive it; after coordinator death, recovery replays the durable claim and fences a runner that cannot report. Transient pipe writes, relay acknowledgements, and in-memory flags are not durable proof of delivery. The `--unsandboxed` path uses the same claim order and then the same signal/grace/forced-kill sequence on its process group.
  - **Independent writers.** The local serialization establishes one order for one continuation. If independently operated coordinators merge incompatible stop and settlement claims for the same member without that common order, projection stops for divergence and reconciliation; neither claim wins by timestamp, UUID, or merge order. The registry transaction, record key, and recovery checks must make that conflict detectable.
- **One final record per member, and no merge precedence.** Revision 3 let a member's late settlement override `cancelled`. Then an input a consumer had already pinned as absent could appear later, so the pinned value went stale (F6).
  - **Who writes a final record.** A launched member's runner writes it. A coordinator writes one for a member whose cancel claim won, and recovery writes one in exactly the fenced case below.
  - **A launched member with an unknown result, after a `GroupStop`.** Its runner can never report: the sandbox helper dies with its coordinator (`PR_SET_PDEATHSIG`, `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:211, 342`), and the Waking result is written in the coordinator's process (`waking.rs:1286`). If no settlement claim won, recovery admits or replays the member stop claim, then closes it `cancelled { started: true, outcome: unknown }`, with no artifacts. If a settlement claim won, recovery instead finishes that settlement from durable staging; a missing or corrupt stage is held for repair. A final record already in the selected lineage remains authoritative. This is the fencing fact the landed `safe` ambiguity path already permits: the old runner cannot write after its coordinator has died. Revision 7 held every such member until an operator resolved it, which no landed record supports and which could leave a run stuck forever (round 3, M1).
  - **Fail-fast members must be fenceable.** A member declaring `ambiguous_retry = "unsafe"` cannot be in a fail-fast group. Effect-capable members are already refused (below), so every fail-fast member is `safe`.
- **Determinism.** The stop count only grows, and cancellation happens only after the count exceeds the tolerance. So `"stopped"` holds in exactly those runs where running every member to completion would also exceed it. After a stop the outcome set is `{stopped}`, or empty when `"stopped"` is not declared, and count forms are not evaluated (§4.7), so set-valued selection leaves this argument unchanged.
  - **What is admitted next** is independent of completion order, because the cohort result body is order-free (§4.7).
  - **What is cancelled is not.** Which members were cancelled, and therefore which member artifacts exist, depends on timing.
  - **Reading member artifacts.** They may therefore be read only as optional inputs under `"stopped"`, threshold, `any`, or disposition outcomes. Their presence or absence is recorded in `ResolvedInputSet`, and it never changes afterwards, because the group result waits for final records. A consumer's reuse key may still differ between runs. `giwri check` lists every timing-dependent input (§4.1). Under `{ all = "<label>" }`, every member resolved with that label, so non-optional reads are allowed; this is the only alternative that implies it.
- **Restrictions.**
  - A member with external-effect authority, meaning a Publish boundary or a Runtime granting network access, cannot be in a fail-fast group. Its cancellation would leave an effect ambiguous. *(Amended 2026-12-26: a command that declares `ambiguous_retry = "safe"` may be a member, because that declaration already accepts an ambiguous effect. A Publish still may not.)*
  - **Resume, only when a `GroupStop` exists** for the member's group occurrence:
    - A member with no launch claim is claimed `cancelled`, through the launch-or-cancel key.
    - A member whose launch claim was recorded at dispatch but which has no Waking is closed `cancelled { started: false }`. The dispatch claim is the fence: the worker ran in the dead coordinator's process and can no longer record a Waking. Revision 8's wording left such a member stranded, M1's symptom again (U4).
    - A launched Waking with no result is closed `cancelled { started: true, outcome: unknown }`, not replayed. This supersedes landed `safe` replay (AR-03; `crates/giwri-engine/src/instance_recovery.rs:316-325`, `crates/giwri-cli/src/awaken_command/resume.rs:1610-1622`) for fail-fast members after a stop only (§8).
    - A member between attempts, should a retry policy ever exist, is authorized no further attempt and closes `cancelled { started: true }`.
  - **Resume with no `GroupStop`** treats members exactly like any other Activation, under the landed recovery rules. A crash never cancels anything by itself.
- **Counting.** `cancelled` is never a leaf. The group result is.
- **Supersedes** the contract's "a successful terminal branch does not cancel a failed sibling", for fail-fast groups only.

**The new disposition `cancelled`** needs:
- a domain `Disposition` variant;
- the `DetailCode` `group_stop`, carrying the group, whether the member had started, and the stop key;
- an `AttemptKind`;
- a sandbox `TerminalOutcome` (`crates/giwri-sandbox/src/boundary.rs:134`);
- the schema-2 GatherPopulation layout (§4.9).

### 4.9 Fan-out: Gather outcomes, and the Expansion/Gather contract

Runtime Expansion/Gather does not exist yet (`crates/giwri-engine/src/scheduler.rs:1124-1131`). This plan parses and validates its authored surface, and fixes the contract the later runtime plan must honour, so that the control model and its syntax already work with it.

1. **Templates.**
   - The site names its template (`template = "…"`), as landed. A template may serve several sites (`docs/authored-surface-schema.md:441`).
   - The template declares the item as an ordinary input: `{ from = "expansion.item", target = …, access = … }`. That marks it as a template in its own syntax.
     - This replaces the site's `item` key (`docs/authored-surface-schema.md:439`).
     - Validation refuses a template without exactly one `expansion.item` input, and a non-template with one.
   - `key` names the item field that gives each member its stable identity.
2. **Admission.** Templates are admitted only by their site.
   - The site is an ordinary consumer. Its `collection` is a requirement, so its anchor is that collection's producer.
   - Each member's Activation is anchored on the site's anchor plus its key.
   - A template's other inputs resolve through the member's anchor history (§5.4), and never give the template an admission of its own: members are admitted when the site's anchor settles, as landed. So each such input's producer must be a skeleton ancestor of the site, or impossible in that visit (§5.2 "Templates"). This relaxes the landed refusal of template inputs (`docs/authored-surface-schema.md:440`), which pull resolution makes unambiguous.
3. **Members are unordered siblings.** A requirement on a template's slot from outside its expansion is refused, because there is no "nearest" among concurrent members. Gathers and groups are the only consumers of a population.
4. **Gather outcomes.** A Gather may declare count outcomes (§4.7). It is then a cohort gate whose outcome set is evaluated once every member has settled.
   - This supersedes "not privileged Gather modes" (`docs/authored-surface-schema.md:375, 447-448`), for count outcomes only. Richer population logic stays in a gate Summon over the Gather.
   - A Gather whose expansion is a member of a fail-fast group may not declare outcomes. The group's outcome is the decision there, and the Gather's counts would depend on timing.
5. **Schema 2.** The population has a new layout and digest context. Schema 1 is frozen and forbids a new disposition (`docs/gather-population-record-encoding.md:25-31, 204-222`). Schema 2 always records each member's key, disposition, outcome labels, `cancelled` detail, and selected `member-slot` value, plus the Gather's cohort result as `outcomes`: sorted, distinct names, possibly empty, as in `GroupResult`.
6. **Inside loops.** Expansion inside a loop body is allowed, which lifts the contract's no-expansion-in-cycle rule. Each visit re-expands, and expansion, member, and Gather identities are scoped to the visit path.
7. **Groups over expansions** follow §4.8, including fail-fast over a dynamic population, with n fixed at the recorded population size.

## 5. Topology and admission

### 5.1 Dependency graph

There is one edge `P → C` for every fact source `P` that `C` names in any of these:
- `input` and `stdin`, including optional inputs;
- `when` and `again` atoms;
- `state.initial` and `state.previous`;
- an expansion site's `collection`, and the edge site → template (the template reads `expansion.item`);
- a Gather's `expansion` (site → Gather), and template → Gather;
- a group's `members`.

Group results, Gather outcomes, and `Exhaustion` facts are nodes. An `Exhaustion` node is placed downstream of every producer named in its loop's `again`. The **acyclic skeleton** removes each entry's back-edge dependencies (§4.4), and every frontier, dominance, and membership computation uses it.

### 5.2 Loop forest from declarations

Back edges are declared, so loop structure is computed rather than inferred.
- **Members.** The members of entry `E`'s loop are `E`, plus every node on a skeleton path from `E` to the producer of one of `E`'s back-edge dependencies.
  - **Closed under nesting.** If a member is another loop's entry, all of that loop's members join too. This is iterated to a fixpoint.
  - Without closure, a nested loop with a continuation-only member, such as §2.2's loop with `fold` placed inside an outer loop, was refused as overlapping. §2.3 passed only by accident (F1).
- **Refusals,** each located:
  - a cycle in the full graph not closed by declared back-edge dependencies (`UnboundedCycle`);
  - two loops that overlap without nesting;
  - parallel siblings;
  - a node heading two loops;
  - a back-edge dependency on a non-member;
  - `max_visits` without back-edge dependencies;
  - nesting deeper than the limit, or a worst case above the ceiling (§4.4).
- **This replaces:**
  - the single-cycle proof in `crates/giwri-ritual/src/recurrence.rs`, including `MultipleCycles`, `AmbiguousBackEdge`, and `acyclic_without` at `:158`;
  - the single-`max_visits` check (`typed_control.rs:28`);
  - the requirement that the cycle entry be a Ritual entry (`typed_control.rs:74`).
- **Computed scope.** Every node — Summon, cohort result, Gather, expansion site, `Exhaustion` — has one **scope**: a loop, or the root. Its Activations live in a visit of that loop, whose path names every enclosing visit. Revision 6 replaces revisions 4–5's *attachment*, a second, per-Activation notion that kept generating defects (N1, R1–R3), with this single static one.
  - **Members.** A member of loop `L` (after closure) has scope `L`, its innermost enclosing loop, also called its **context**. A node in no loop, and no loop's visit, has scope root.
  - **Once facts.** A fact `F` is a **once fact of `L`** when no reachable state (§7.1) has `F` settled on a visit of `L` that continues. `L`'s own `Exhaustion` and every gate outcome of `L` that excludes `again` are once facts of `L`. So is a nested loop's once fact that §7.1 shows never co-occurs with `L` continuing, for example `exhausted implement` for `prep`, because it never co-occurs with `review: revise`.
  - **Alphabet-independent.** Once-fact status is decided as if every producer could settle with every failure disposition, not only those in its derived result alphabet. So a node's scope, identity, and ceiling never change because a Summon's failure modes were derived differently. This is conservative, and changes no specimen (S3). Its accepted cost: it can refuse a sound outer `again` when a failure handler that can never fire could continue the nested loop (T3).
  - **Lifting.** A frontier fact's **lifted scope** starts at its producer's scope and moves to the enclosing loop for as long as the fact is a once fact of the current one. `decide: done` lifts from `review` to the root; `Exhaustion(inner)` lifts from `inner` to `outer`, and no further if `outer` can still continue after it (R1).
  - **Non-members.** A non-member's scope is the deepest lifted scope among its frontier facts, over all its alternatives. The lifted scopes must lie on one nesting chain, across all alternatives, or the node is refused, located. When alternatives lift to different scopes on one chain, the deepest is the node's scope: §2.2 `report` with `done` and `exhausted` both lifting is unaffected, and a `report` whose alternatives lift to `round` and to the root takes `round`. Revision 6 refused that case although it is sound (S1). A **side branch** is simply a non-member whose scope is a loop: `log` reading `review.notes` lives in each `review` visit, admitted once per visit, without being a member and without recurring by back edges (F2). Its consumers inherit that scope through the same rule (N1), including through cohort results, Gathers, and `Exhaustion` nodes, which are nodes like any other (R2).
  - **Templates.** An expansion template has its site's scope, and each member's Activation lives in that visit. A template's own inputs, other than `expansion.item`, must each come from a skeleton ancestor of the site, or from a producer that cannot be admitted in that visit. That holds for optional inputs too. A member has no admission of its own, so an input from anywhere else would be read with nothing ordering it: revision 7.1 counted such inputs as frontier facts, which made the decided-at-the-anchor check pass vacuously (round 3, Mo6). Inputs from site ancestors resolve through the site's history like any non-frontier input. Revision 6 let a lifted template input escape every check, so a member in `review#1` could read `review#2`'s `report` (S2). Revision 7 counted them for scope consistency only: that still let the cross-visit read through (T1), let optional template inputs cross visits (T4), and refused a sound read of a site ancestor such as §2.3 `code_review` reading `plan.draft` (T2).
  - **Scope consistency.** Every frontier fact's lifted scope must be the node's own scope or an ancestor of it. For a member of `L` this forbids anchoring on a fact local to another loop's visit: `m2` in loop `q` anchored on `log`, which is local to `review`, is refused with "anchor it on a once fact of `review`" (R3). Non-frontier requirements are unaffected; they resolve through history (§5.4).
  - **One admission per scope.** Exclusivity (§7.1) is per scope, and every node is admitted at most once per visit of its scope. There is no second identity component. Per-Activation identity, `why`, `report`, the topology documents (§7.4), and the work ceiling all use the scope path.

**Guarded membership frontier.** A conditionally required source depends unconditionally on its classifier's authoritative completion; whether the source itself is mandatory is derived from that completed outcome set for this occurrence. All selected sources must resolve before the consumer admits. Non-selected sources record explicit absence with classifier provenance. This is a derived finite selected set, not a mutable push-routed branch counter. Independent producer guards must not create timing-dependent admission alternatives.

### 5.3 Frontier, anchor, and admission

For a Summon `C`, take each alternative `A` of its `when`, or the single implicit alternative "inputs resolved". For a loop entry's visit n+1, take each alternative of `again`.
- **Requirements of `A`.** These are:
  - the producers named by `A`'s atoms;
  - `C`'s unconditional non-optional inputs that are not previous-visit inputs; for a conditional required input, its **classifier** unconditionally, plus the selected source producer **only if** the authoritative current-occurrence outcome set contains its guard label;
  - for a loop entry's visit 1, the slot `initial` sources;
  - for visit n+1, the `previous` sources.
- **Frontier of `A`.** The requirements whose nodes are not strict skeleton ancestors of another requirement's node.
- **Admission.** `C` is admitted by `A` in scope `S` when all of these hold:
  - `A`'s frontier facts have settled in `S`;
  - `A`'s atoms hold;
  - every requirement resolves (§5.4);
  - for a continuation-only Summon, a continuation follows (§4.4).
- **Anchor.** The settled frontier facts are the admission's anchor.
- **Decision point.** For `again`, it is the frontier of the atoms only, which excludes `previous` (§4.4).
- **Step order.** A scheduler step repeats until nothing changes. In each round it records decision points and `Exhaustion` facts first, and then evaluates admissions. Because every conjunct is a function of facts, the order only fixes when facts are recorded, never which ones (spike decision 6).

| Summon | Alternative | Frontier | Decision point |
| --- | --- | --- | --- |
| `review` visit n+1 (§2.2) | `decide: revise` | `fold` (`previous`) | `decide` |
| `implement` visit n+1 | `test_shards: fail` | the `test_shards` group result | the same |
| `implement` visit n+1 | `code_review_results: changes` | the Gather | the same |
| `escalate` | `exhausted implement` | the `Exhaustion` node | — |
| `review` (§2.3) | `code_review_results: approved` | the Gather | — |
| `split` | `test_shards: pass` | the group result | — |

`review`'s `implement.work` and `plan.draft` are skeleton ancestors of the Gather, so they resolve through history (§5.4).

**Occurrence-qualified conditional reads.** The causal-latest algorithm in this section continues to govern ordinary historical and optional inputs. A *conditionally required current-occurrence* input instead resolves the classifier and selected producer at the consumer's exact parent-qualified visit identity. A resolved classifier missing the named label proves `Absent` in that visit and **fences the historical walk**; a selected pending producer waits; a selected failed producer never falls back. This special resolution contract is not an implicit change to any existing optional source. The consuming admission records the exact classifier fact and selection proof as part of its causal input basis. See [conditional eligibility §3–5](../docs/conditional-outcomes-and-causal-eligibility.md).

### 5.4 Input resolution: the bounded causal walk

**The ordinary historical lookup rule.** An **unguarded** input from producer `P`, read by `C`, resolves to the **causally latest Activation of `P` in `C`'s causal history, without leaving `C`'s enclosing visit**: the `P` in that history that no other `P` in it causally follows. If there is none, the input is absent if optional, and unsatisfied otherwise. This is "the most recent `P` before me, within my round" (owner decision), governing ordinary input and optional historical reads. **Current-occurrence guarded sources use the separately declared rule above;** they must not walk into previous visits through a negative-selection fence. The cases below describe ordinary lookup, not an override of conditional eligibility.

"Latest", not "first met on some path": walking each path back separately can meet different `P`s first. In §2.2, `decide#2` reading `summarize.summary` meets `summarize#2` through its anchor, but `summarize#1` along `check#2 ← review#2 ← fold#1 ← decide#1`. `summarize#1` is an ancestor of `summarize#2`, so the latest is `summarize#2` (U2).

**Causal, not temporal.** The history is the recorded graph of admission anchors and resolved inputs behind `C`'s anchor. It is never wall-clock order or completion order. A Summon running in parallel in the same visit is not an ancestor, so it is never found, however early it finished.

**Bounded by the enclosing visit.** The walk stops at the start of the visit of `C`'s enclosing loop: for a member of `L`, the walk may go back through earlier visits of `L` and through inner loops, but never into an earlier visit of a loop *enclosing* `L`. Without the bound, `prep#2/plan#1` reading `plan_check.notes` would walk back through round 1's `review`, `implement`, and planning, and receive round 1's "ready" notes as its reason to revise (round 2, M2). Values that must cross a round are declared as `state` (§4.4).

**Consequences.**

| Reader and input | Walk | Latest `P` |
| --- | --- | --- |
| `review` reads `code.work` (same visit, upstream) | `review#n` ← `code#n` | `code#n` |
| `m` optionally reads `p.out`, and this visit's alternative skipped `p` | back past visit n, which has no `p` | the most recent earlier visit's `p`; absent on visit 1 (V3) |
| `code` reads `review.notes` (same loop, downstream) | `code#n` ← `attempt#n` ← `review#(n−1): changes` | `review#(n−1)`; absent on attempt 1 |
| …when attempt n−1 never reviewed | back through attempt n−1 into attempt n−2 | `review#(n−2)`, the most recent review (U1) |
| `code` reads its own `code.work` | … ← `review#(n−1)` ← `code#(n−1)` | `code#(n−1)`; absent on attempt 1 |
| `implement` reads `plan.draft` (an inner loop that has exited) | `implement#1` ← `plan_check: ready` in `plan#2` ← `plan#2` | the exiting visit, `plan#2` (this settles F8's direction) |
| `escalate` reads a test report | `escalate` ← `Exhaustion` ← the final visit | the final attempt's |
| `escalate` reads the review population after a final attempt that failed its tests | back past the final attempt | the most recent attempt that reviewed |
| a member reads a lead-in fact on visit 5 | back past visits 4…1 to the lead-in | the same fact on every visit |
| `prep#2/plan#1` reads `plan_check.notes` | stops at the start of `prep#2` | absent |
| an inner member reads an outer member that runs after the inner loop | stops at the start of the outer visit | never found: refused, use outer `state` (V1) |
| a frontier producer | the anchor fact itself | the anchor (F3a) |

**Checks that keep the walk deterministic.** Validation proves, using the reachable-state analysis (§7.1):
- **Unique.** There is exactly one latest `P`. Two `P`s with neither causally after the other can be in one history only at a cross-visit join, and the join rule refuses those. The **uniform-lifting rule** proves it: for each loop `L`, a consumer's frontier facts from inside `L` must either all lift out of `L` or all stay local to `L` (§5.2). That refuses joining a side-branch fact, local to every visit, with the loop's real exit (F3c), and accepts joining two consumers that both lifted out, such as two anchored on `{ any = [done, exhausted] }` (N3).
- **No parallel ambiguity.** If several concurrent Activations of `P` can be on the walk, such as expansion members, there is no single latest one, and a read from outside the expansion is refused (§4.9).
- **Decided.** Which `P` is latest cannot depend on timing (§4.1). For a previous-visit input, that is checked at the admission of the visit it is read in (§4.4). An optional input whose producer can never be in the history is refused as undeliverable rather than as timing-dependent (U5).
- **No cycle without a loop.** A read that would need the walk to find a later sibling loop's fact is a cycle with no loop to close it, refused by the skeleton check (§4.4).

**State and iteration** references are walked the same way, to the visit of their loop: the current visit for a member, and the exiting visit for a reader after the loop.

**Recorded.** The selected facts, and explicit absences, are pinned in `ResolvedInputSet` at authorization, each with its **resolution kind**: same visit, previous visit, lead-in, exited loop, enclosing scope, or absent. `why` and the topology overlay (§7.4) show the kind; it is recorded rather than recomputed, so a view never re-derives it. No value is carried on an edge record.

**Negative eligibility and authored outcome sets (schema amendment).** A non-selected conditional Summon creates **no** Activation/attempt/terminal disposition. Its eligibility can be reconstructed from an exact completed classifier fact plus pinned Ritual and visit path. If a consumer admits, its `AdmissionDecision` and `ResolvedInputSet` must pin that classifier fact and selection result, including explicit `Absent` when excluded, so recovery cannot reinterpret the source using older history. `ActivationResolution` and the reuse witness must carry or verifiably reconstruct the canonical outcome set. Physical record encodings, lineage recovery, and historical singleton decoding need versioned conformance; the Rust spike's `GuardProof` is not a persisted schema.

### 5.5 Records and identity

- **`AdmissionDecision`** (new) replaces producer-owned `RouteDecision`.
  - **Key:** `(scope continuation, consumer, scope path, unordered anchor fact IDs)`. The **scope continuation** is the first continuation of the lineage, retained across resume, as the landed `LoopVisitKey` already uses (`loop_visit_record.rs:166-177`). `resume` mints a new continuation on every call (`instance_recovery.rs:447-450`), so a key on the plain continuation would re-admit `split` after a crash, or miss a `GroupStop` recorded before it (round 3, Mo5). The same applies to `LoopVisitKey` and `GroupStop`.
  - **A loop entry's decision** is scoped to the **parent** visit path. The decision mints the child `LoopVisit`, and the entry's Activation lives in that child visit. Revision 3 left this unspecified (F4).
  - **An `Exhaustion` fact** belongs to the final visit, and its context is the loop (spike decision 4).
  - **Body:** the matched alternative, plus the **evaluated facts** it read: for each atom, the fact and selector it was evaluated on, and for an `attempt` atom the governing `WakingResult` (contract `:150`), as `RouteDecision` records today (`route_decision_record.rs:248-262`). Invocation, state, and iteration selectors read by `value` atoms are included.
  - **Transaction:** it is admitted once per key, in the same transaction that creates the Activation and, for a loop entry, the `LoopVisit`. A same-key claim with a different body is a divergent claim, handled as today.
- **`LoopVisitKey`** becomes `(scope continuation, loop entry, parent LoopVisit or root, ordinal)`. Today it has no parent (`crates/giwri-engine/src/loop_visit_record.rs:161-170`). Two admissions of the same visit under different anchors would conflict on this key, and §7.1 exclusivity prevents them statically.
- **`LoopVisit`** origins on ordinal 1 may be lead-in resolutions or Capture observations. Today ordinal 1 refuses an `ActivationResolution` origin (`loop_visit_record.rs:69-77`, `:713-725`). An explicit Capture Summon yields `ValueSource::Capture` with no resolution (`awaken_command.rs:2626-2652`).
- **Re-keyed on `AdmissionDecision`:**
  - `LoopVisit.back_edge_decision` (`loop_visit_record.rs:161, 398`);
  - an Activation's origin (`ActivationOrigin::IncomingEdges`, `scheduler.rs:424-434`; `provenance.rs:1943-1951`; `activation_origin`, `scheduler.rs:1995`), and `ActivationRecord.obligations` (`provenance.rs:1949, 2233-2252`), which becomes the `AdmissionDecision` reference;
  - `LoopVisit` carries, which today require `previous`'s origin to be exactly the previous `LoopVisit` (`loop_visit_record.rs:713-723`). They must accept a `previous` source resolved through a nested loop's exiting visit (F5);
  - input-resolution projections (`input_resolution.rs:267`);
  - `TerminalOccurrence`. **Withdrawn (owner, 2026-11-28).** No leaf is recorded. Every leaf is derived at quiescence from immutable recorded facts and the pinned definition (§6), and `report` and verification read that derivation. A recorded copy would be a second source of truth that could disagree with it. The producer-routed family was removed with the push model.
- **Removed:** `EdgeObligation`, whose live frontier is now derived (§6); `RouteDecision`; and `JoinDecision`, which becomes an `AdmissionDecision` whose anchor spans several producers.
- **New fact records:** `GroupResult`, `GroupStop`, `Exhaustion`, the schema-2 Gather resolution, and the fail-fast **launch claim** and **cancel claim** on a member's final-record key (§4.8). A launched member's **member stop claim** and **member settlement claim** are separate records on the same group-occurrence/member arbitration key; the settlement claim binds durable private staging and stable final record identities. Claim ordering is decided under per-continuation serialization and the group-occurrence mutex; incompatible claims found after a merge are divergence (§4.8, Q7).
- **Owning continuation (Y1).** Every new family, `AdmissionDecision` included, records the continuation that wrote it, beside its causal key. Landed recovery places every control record in a lineage by its own continuation field (`BranchOwnership::read`, `crates/giwri-engine/src/instance_recovery.rs:2343-2560`), and keeps only lineage members (`compose_segments`, `:2933`; `selected_records`, `:1160-1168`). The causal key keeps the scope continuation, so a resume recognizes an existing decision. Lineage membership uses the owner, so two resumes from one frontier, which share a scope continuation, never see each other's `GroupStop`. "Same key, different body" compares the semantic body, excluding the owner and the record UUID.
- **`skipped`.** No admission path produces it. A never-admitted Summon has no Activation, and a continuation-only Summon on an exhausted visit is simply not admitted. `upstream_not_activated` is retired. Phase 1 inventories every other use of `skipped` and decides whether the variant stays.
- **Registration of new families.** `AdmissionDecision`, `GroupResult`, `GroupStop`, `Exhaustion`, the launch, cancel, member stop, and member settlement claims, and the schema-2 Gather each need: a `DigestDomain` entry; verification; `why` rendering (contract `:148`); membership in `is_execution_segment_family` where applicable (`provenance.rs:2180-2201`); an owner arm in `BranchOwnership::read` and lineage composition (Y1); and support in CAS reclamation's record-reference walk, which fails closed with `UnsupportedRecordFamily` (`local_cas_reclamation/record_references.rs:52-120`). Pending settlement claims must also protect their durable staging and already-published values during recovery and reclamation. Without the reference walk, reclamation would refuse every project that ran a loop or group.
- **Schemas.** Each changed family bumps its own `SCHEMA` constant. `CANONICAL_RECORD_SCHEMA` is **not** bumped: it versions content identities too, and bumping it would re-identify every `DocumentIdentity`.

## 6. Quiescence and terminal outcomes

**Claims.** A settled fact is **claimed** when any of these anchors on it or consumes it, **in any scope**:
- an `AdmissionDecision`;
- a cohort result;
- an `Exhaustion`.

Revision 3 limited claims to the fact's own scope and enclosing ones. That missed consumers in deeper scopes, such as a member of an inner loop reading an outer fact, which produced spurious `success` leaves (F4). Claims and leaves are counted per Activation: a claim on any of an Activation's facts claims the Activation (spike decision 5).

**Potential claimants.** They are known statically from §5.1.

**Impossible claimants.** A claimant is impossible in scope `S` when:
- its atoms are false on settled facts;
- a requirement is final-absent;
- or no unsettled or admissible Activation in `S`, or a scope nested in it, could still supply a missing frontier fact.

That is computable over the finite unrolled graph. Held claimants (below) keep the question open.

**The live frontier is derived, not stored.** `report` computes it from facts, with the same computation the scheduler runs at every step. It classifies each potential claimant as one of:
- **active:** admitted, and queued or running;
- **admissible:** all conditions hold, but not yet admitted. This is transient within a scheduler step, and visible after a crash;
- **waiting:** not impossible, and not yet admissible, including when none of its frontier has settled;
- **held:** kept open by a blocked ambiguity that only reconciliation can settle: an `unsafe` ambiguous Waking, or an unresolved boundary Activation such as a Publish with no recorded outcome (`resume.rs:465-479`). It keeps the landed whole-branch resume refusal. A fenced `safe` member after a `GroupStop` is never held (§4.8);
- **closed:** impossible.

A run is finished when no claimant is active, admissible, waiting, or held. A derived frontier cannot drift from the facts. If it ever proves slow, a cache may be added as an explicitly non-authoritative projection that can always be rebuilt (owner decision 2026-11-07).

**Terminal leaves** (contract `:160`). "Ends unclaimed" is a statement from absence, so leaves are classified only on a quiescent branch (no claimant active, admissible, or waiting). Before quiescence a settled fact nothing has claimed yet is reported as **unclaimed**, not as a leaf, except a fact of a node no plan node depends on, whose leaf no continuation can change (owner direction 2026-11-27; decision log, slice 6).
- **`blocked`:** a resolved fact that ends unclaimed, where some potential claimant required it and became impossible only because a co-requirement is final-absent. It is counted within failure. Two examples:
  - a stranded join sibling;
  - a resolved lead-in of a loop whose visit 1 can never come because *another lead-in requirement* is final-absent.

  A lead-in stranded by a gate's decision is not blocked. If `review` has `when = gate: go` and `gate` says `stop`, the lead-in is a `success` leaf. The decision was an answer, and nothing failed. Revision 3's example contradicted its own definition here (F9).
- **`success`:** any other resolved fact that ends unclaimed, including an unclaimed declared outcome.
- **`failure`:** a failure that ends unclaimed. A handled failure is not terminal.
- **`exhausted`:** an `Exhaustion` that ends unclaimed. It is counted within failure.
- A `cancelled` member is never a leaf. Its group result is. Joined paths count once.

**Inferred unsatisfied-input annotation.** When a missing requirement's producer is itself a `failure` leaf, that leaf is annotated with the gap, without adding an occurrence. Example: *"`b` ended `execution_failed`. `d` required `b.file`. No Summon handles this outcome."* No annotation is added when the producer's result was handled.

## 7. Guardrails

### 7.1 Reachable-state analysis

Exclusivity and "decided at the anchor" are properties of **reachable** fact states, not of the joint outcome space. Enumerating the joint space, as revision 2 did, refuses every specimen loop (§16).

Validation explores an abstract model of one scope at a time.

**The abstract model.**
- **Admission.** Each Summon, cohort gate, and expansion site is admitted only when its alternative's conditions hold in that state. A fact exists only where its admission was possible.
- **Results (0.6).** An admitted producer settles nondeterministically with a **set** of any simultaneously satisfiable authored outcome labels on `resolved` (including the empty set where the contract permits), or one engine-defined failure disposition. The outcome alphabet and classifier/slot constraints must cover every reachable co-holding set, not assume exclusive singleton labels.
- **Cohort outcomes.** A static group's outcome set is computed from its members' abstract results. An expansion's cohort outcome set is a nondeterministic choice among its reachable outcome sets, the empty set included where coverage has a gap (§4.7). Cohort labels then behave like a Summon's labels.
- **Visits** are abstracted by two booleans: first or later, and final or not. The facts of visit n−1 are available only on a later visit.
  - On a later visit, previous-visit inputs are present or absent according to the abstract state of visit n−1.
  - On a final visit, an `again` that holds becomes `Exhaustion`, never a continuation.
- **Loop exits.** An inner loop is summarized by projecting *all* of its reachable states, not only its exit states, onto the nodes visible outside it. Each projected node keeps a "may still be admitted / never" flag, for the decided-at-the-anchor check.
- **Conservative default.** An outer fact that is not a skeleton ancestor of the scope's entry counts as undecided.

**Order.** The §7.3 satisfiability checks run first. An atom that no reachable state satisfies is reported there, and is not presented to rule 1 of §7.2 as an ungated `again` (S5).

**The checks.** Each must hold in every reachable state:
- the alternatives of one predicate are pairwise exclusive **after** same-classifier outcome OR has been normalized into one atomic membership predicate; independently racing alternatives are still refused;
- a loop's `again` alternatives exclude every continuation-reaching exit claimant of the same visit (§7.2);
- every optional input is decided at its anchor (§4.1);
- every timing-dependent input is optional, and is listed (§4.1);
- every node's computed scope is well defined: once facts and lifting, one nesting chain, agreeing alternatives, and scope consistency (§5.2);
- every join satisfies the uniform-lifting rule (§5.4).

**Limits.** The documented limit is 10⁵ abstract states per scope, and a larger space is refused. The spike measured at most 1,988 states per scope, and 492 per projection, for §2.3 with crashes. Abstract size does not grow with budgets, because a visit is two booleans. It grows with result alphabets and the number of parallel members.

**Soundness evidence.** The spike checked this analysis against exhaustive exploration of every specimen and mutation, through revision 7.1 (§16). **Result alphabets.** The analysis needs each Summon's possible results. From landed code: every command Summon can produce `execution_failed`; `contract_failed` needs at least one slot or a value gate (`terminal.rs:1019-1029`); `input_conflicted` needs overlapping deliveries; Capture produces only `resolved` or `execution_failed`; Publish adds `publish_ambiguous`; `cancelled` only in a fail-fast group; `abandoned` nowhere. Phase 5 derives this table; an under-approximation would make exclusivity unsound, so derivation must be complete, and lifting stays alphabet-independent (§5.2).

**What it accepts in the specimens.**
- `decide: revise` versus `exhausted review`: on a final visit `again` becomes `Exhaustion`, so they never hold together.
- `test_shards: fail` versus `code_review_results: changes`: no Gather is reachable unless `test_shards: pass`.

### 7.2 Gate-anchored loops

These are located refusals.
1. **`again` is gated, at the loop's own level.** Every atom of a loop `L`'s `again` must name a gate outcome, a cohort-gate outcome, or an `Exhaustion` whose fact's lifted scope (§5.2) is `L` itself. That covers gates whose scope is `L`, cohort gates over them, a directly nested loop's `Exhaustion`, and a nested loop's gate outcome that excludes that loop's own `again`. Revision 5 refused the last of these although it is sound (R4).

   An `again` naming an inner gate outcome that does *not* exclude the inner `again` is refused. That fact settles once per inner visit, so the outer decision point would fire several times per outer visit. After membership closure (F1), an overlapping-loops shape could be accepted as nesting this way, which gave two `Exhaustion` facts and a conflicting decision for one visit (N5). To continue the outer loop on an inner result, anchor on an exit consumer of the inner loop that is a direct member of `L`.
2. **Exits are gated.** Take a Summon `X` outside loop `L` whose frontier includes a fact of a member of `L`. That is, `X` *exits* `L`. If `X` can reach a continuation, it must be anchored on one of these:
   - a fact whose lifted scope (§5.2) is outside `L`: a gate outcome of `L` that excludes every `again` alternative (§7.1), `L`'s exhaustion, or a nested loop's once fact that also lifts out of `L`;
   - an outcome-specific slot of such an outcome.

   Revision 6 listed only `L`'s own gates and exhaustion here, which refused a sound exit on a nested once fact; R4 had fixed the same gap in rule 1 only (S4).

   A continuation is a parent back-edge dependency, or a later sibling loop's entry. The rule applies only to the loops that `X`'s frontier exits. Non-frontier reads of other loops resolve through history (§5.4), and those loops' own exit consumers carry the rule. In §5.2's terms: a non-member whose computed scope is `L` must not reach a continuation of any loop enclosing `L`, nor a later sibling's entry.

   **Side branches,** which reach no continuation, are unrestricted. They run once per visit by design, scoped to the loop they read from.

   Example refusal: *"`review` exits `implement` and can reach `prep`'s `again`, but its frontier `implement.work` resolves on every `implement` visit. Anchor it on a gate outcome that excludes `implement`'s `again`."*
3. **Cohorts.** No predicate names an individual group or expansion member. Non-optional reads of member artifacts are legal only under `{ all = "<outcome>" }` outcomes.

### 7.3 Satisfiability and coverage

- **Refused:**
  - a non-optional requirement that is unsatisfiable on every reachable path;
  - a `when` that no reachable state satisfies;
  - an `evidence-from` outside the failure dispositions that carry evidence (`docs/authored-surface-schema.md:369`);
  - **an automatic re-Publish.** A Publish Summon any of whose alternatives can be satisfied by an upstream `publish_ambiguous`, directly, through `.disposition`, or through a cohort outcome that counts it. This replaces the landed producer-side guard (`crates/giwri-ritual/src/graph_structural.rs:693-760`: `PublishAmbiguousOnNonPublishSummon`, `AutomaticPublishRecovery`), which pull removes. `publish_ambiguous` may still drive diagnosis, notification, or review Summons, and `<publish>.disposition` delivers it to them as a fact, not a value of the Publish (amending `authored-surface-schema.md:367`) (round 3, Mo3).
- **Acknowledged by the author** (owner decision 2026-11-27): `[ritual.acknowledge.<node>]` names a report by its code and subject; `giwri check` marks it, `giwri check --strict` exits 3 on any report not acknowledged, and an acknowledgement naming no report is refused (`stale_acknowledgement`). It changes no admission.
- **Reported by `giwri check`, not refused:**
  - every declared outcome that no claimant handles, which ends as a default terminal outcome;
  - every failure disposition with no handler, with its terminal outcome and annotation. For example: "`unit_tests` exit 2 is `execution_failed`, which stops `test_shards`, which then answers `fail`. A crash and an answer take the same continuation." The author can then decide whether `stop-on` should include crashes;
  - cohort coverage gaps, where no declared outcome holds and the cohort resolves with no label, and, only when a gap exists, member results named by no outcome or `stop-on` (§4.7);
  - timing-dependent member reads (§4.8);
  - continuation-only Summons that run on the final visit (§4.4);
  - side branches that run on every visit.

### 7.4 Topology documents and graph views

The scheduler and validator compute the whole control structure: loops, roles, claimants, cohorts, and the visit tree. That structure is published as **one versioned machine-readable contract**. Every view renders from it: the terminal, the desktop IDE, docs, or a web page. No renderer re-derives semantics from the authored TOML, so every view shows exactly the structure the engine executes.

There are two documents. Both are `giwri-protocol` types inside the crate's existing `PROTOCOL_VERSION` envelope (`crates/giwri-protocol/src/lib.rs:5-62`), each with its own document schema number. They are encoded with `giwri-domain`'s `CanonicalJson`, with deterministically sorted members, so that equal inputs give byte-identical output and diffs stay stable. The CLI emits them through the global `--json` flag (`crates/giwri-cli/src/cli.rs:34`).

#### The static topology document

A pure function of one validated Ritual definition, identified by its definition digest. It is emitted by `giwri graph --json`, and by a new `giwri check --json` alongside diagnostics (there is no `check` command today; phase 7 adds it). It contains:

- **Nodes.** Every Summon, group, Gather, expansion site, template, and the virtual cohort-result and `Exhaustion` nodes. Each node carries:
  - its stable id: the authored name, and for a virtual node its owner;
  - its kind, and its computed scope (§5.2);
  - its **role**: Ritual entry, lead-in, loop entry, member, continuation-only, exit consumer, side branch, template, or cohort gate;
  - its declared **outcome-label set contract** (including potentially co-holding labels), separate from engine disposition;
  - its source location (file, line, column), so a view can jump to the definition. Today the grammar reads `toml::Value` and keeps only key-path locations (`crates/giwri-grammar/src/reader.rs:20-35`). Phase 4 adds a span-preserving parse that records spans in a **location side table** keyed by node and edge ids. Locations are outside definition identity (contract `:168`), so the document is the digest-identified topology plus that side table, and editing whitespace changes the table but not the digest.
- **Edges.** One per §5.1 dependency, each carrying:
  - its source and target;
  - its kind: input, optional input, **conditionally required current-occurrence input plus classifier guard**, previous-visit input, `when` atom, `again` atom, `initial`, `previous`, collection, template, Gather, or cohort member;
  - the outcome or disposition it is conditioned on, and the DNF alternative it belongs to;
  - whether it is a back-edge dependency, which is what separates the acyclic skeleton from the full graph.
- **Loops.** For each loop:
  - its entry, its parent loop, and its sibling order;
  - its members, after nesting closure;
  - its back-edge dependencies, and its budget argument with its declared maximum;
  - the frontier of each `again` alternative at its decision point;
  - its exits, each with its claimant, the gate outcome or exhaustion it is anchored on, and whether it reaches a continuation;
  - its continuation-only members and its side branches.
- **Cohorts.** Each group and Gather with its members (or its expansion site), `fail-fast` with `stop-on` and `tolerate`, its count outcomes, and its feasible range for n.
- **Claimants.** For each producer, every declared outcome and failure disposition, with the claimants of each. The §7.3 unhandled cases are listed too, each with its terminal outcome.
- **Diagnostics.** The §7.1–§7.3 refusals and reports, each with a stable code, a location, and the node and edge ids it names, so a view can highlight them in place.
- **Ceilings.** Each node's worst-case Activation count, with the totals checked against the documented limits.

#### The runtime overlay document

A function of one GraphInstance at one verified registry snapshot. It uses the same computation as `report` and the derived live frontier (§6), so it is never a second source of truth. It is emitted by `giwri graph <graph-instance-id> --json`, and it refers to the static document by its definition digest and node ids. It contains:

- **The visit tree.** Every `LoopVisit`, with its path (`prep#2/plan#1`), ordinal, and budget, and the statuses its facts establish, each monotone: continued (a later visit exists), exhausted (an `Exhaustion` names it), exited (with the consumers outside the loop anchored on facts inside it). A visit has no other status: a node does not know whether anything uses its outputs, so "running" or "ended" is not a fact of a visit (owner decision 2026-11-27).
- **Quiescence,** once per branch: no claimant is active, admissible, or waiting, read off the same derived frontier. What the end means is told by the leaves.
- **Claimants,** each with its live class: active, admissible, waiting, held, or closed (§6). Live classes belong to claimants, not Activations: an admitted Activation is active or settled.
- **Activations.** Each with:
  - its node id and scope path;
  - its `AdmissionDecision`: the alternative, anchor fact ids, and evaluated facts;
  - its state (active) or its settled result;
  - its resolved inputs, each with its recorded resolution kind (§5.4), explicit absences, and timing-dependence flags.
- **Cohort results** with their order-free bodies. Also `GroupStop` facts, and the final record of each member.
- **Leaves,** with their class and any unsatisfied-input annotation: all of them once the branch is quiescent, and before that only those no continuation can change, beside the settled facts unclaimed so far (§6).
- **Snapshot identity.** No registry snapshot id exists today (only the internal `RegistrySnapshot`, `instance_recovery.rs:807`). Phase 6 defines one: the digest of the verified set of record identities the overlay was computed from, so a view can say what it is showing and when it is stale.

#### Renderers

- **`giwri graph`** prints a text view from the static document, overlaid with the runtime document when a GraphInstance is given. `why` and `report` use the same ids and visit paths.
- **The desktop IDE**, and any other view, consumes the same two documents. A view owns its layout, styling, and interaction. The contract carries no coordinates.
- **Contract tests** (phase 1.5) pin golden documents for every §2 specimen. Static documents are byte-identical across runs. Overlays contain UUIDv7 record identities, so their goldens normalize ids to stable placeholders before comparison; after normalization they must be identical across runs and completion orders, apart from the set of cancelled members.

**Not in this plan:** streaming or incremental overlay updates (a view re-reads a snapshot), any layout algorithm, and the IDE view itself (`DEFERRED.md`).

## 8. Supersessions

These landed rules are superseded deliberately. Each is amended in phase 2.

| Landed rule | Location | Replaced by |
| --- | --- | --- |
| Producer-side activation | `docs/control-execution-semantics.md:286` | §5.3 |
| Push control in typed value flow | `docs/typed-value-flow-design.md:65` | §1, §5 |
| The cycle entry is the unique annotated entry, "no other incoming edge", and one back edge | `docs/bounded-recurrence-v1-contract.md:91`; `typed_control.rs:28, 74`; `recurrence.rs` | §4.4, §5.2 |
| Admitted edges create obligations; the requested-but-unadmitted back edge | contract `:115` | §4.4 decision point; §5.5 |
| Binding-derived AND-join within one cycle visit | contract `:117` | §5.3–§5.4 joins |
| Finish condition over selected obligations | contract `:133` | §6 derived frontier |
| Decision order from the local writer lock | contract `:152` | §4.8 one final record per member; §5.5 keys |
| Outcome counting | contract `:160` | §6, adding `blocked` for stranded siblings and lead-ins |
| Static rules: unannotated or multiple cycles, carry sources, structured cohorts, required `from` never optional, no expansion in a cycle, no nested cycle | contract `:170` | §4.1, §4.4, §4.9, §5.2, §7 |
| "A nonzero process has no successful JSON slot" | contract | §4.2, for claimed exit codes |
| "A successful terminal branch does not cancel a failed sibling" | contract | §4.8, for fail-fast groups |
| `carry.first` cannot depend on a prior Summon | `typed_control.rs:504` | §4.4 `initial` |
| `visit.number` fixed at `1..=100` | `typed_control.rs:827-830` | §4.4 iteration shapes |
| `carry`/`visit.*` grammar; the reserved name `visit` | `ritual_document.rs:321-328`; `ritual.rs:1700` | §4.4–§4.5 |
| The site's `item` key, and refused template inputs | `authored-surface-schema.md:439-440` | §4.9 |
| "Not privileged Gather modes" | `authored-surface-schema.md:375, 447-448` | §4.9, for count outcomes only |
| Frozen GatherPopulation schema 1 | `gather-population-record-encoding.md:25-31` | §4.9 schema 2. Schema 1 stays readable. |
| `safe` ambiguous Wakings are replayed (AR-03) | `instance_recovery.rs:316-325`; `resume.rs:1610-1622` | §4.8: a fenced fail-fast member after a `GroupStop` closes `cancelled`, not replayed |
| The provisional S/F/A tally | contract `:162` | §6 leaf classes |
| `resume`, `report`, and `why` over routes, obligations, and joins | contract `:164`; `why static edge` and `why skipped-if` (`crates/giwri-cli/src/cli.rs:418-424`) | §5.5, §6, §7.4; `why` renders admissions, alternatives, evaluated facts, and resolution kinds |
| `evidence-from` names "the triggering failed Waking… that activated the edge" | `authored-surface-schema.md:397` | the failed Activation whose fact the consumer's alternative names (§4.1) |
| Producer-side Publish guards | `graph_structural.rs:693-760`; `authored-surface-schema.md:367` | §7.3 consumer-side automatic re-Publish refusal |

## 9. Comprehension notes

Rounds 1–3 gave the specimens, with no plan, to a newcomer. Revision 3 changed the syntax, or the specimens' comments, wherever the newcomer misread them.

**Round 3 (revision 7.1), and what revision 8 does about it.** The reader traced both loops correctly, including exhaustion, skipped `fold`, and nested restart. Its top confusions were about visibility:
- *Previous-visit inputs look like current-visit inputs.* The owner chose not to mark them: the execution model is stated once (§3.1, "the most recent fact before you, within your round"), §2.5 shows it on a coding agent, and `giwri graph` marks such inputs. Round 4's comprehension reader receives §3.1 with the samples, to test whether the stated model is enough.
- *Loop bodies and nesting are never declared*, and *inner-loop resets are invisible.* §3.1 points 4–6 state them; `giwri graph` renders them.
- *`fold`'s hidden rules.* Stated in §3.1 point 7 and the §2.2 comments.
- *A zero-review Gather counts as approved,* and *percentages and the denominator are undefined.* Both are defined (§4.7). Since 2026-11-26 a percentage `at-least` (and so `all`) is false at n = 0 and its `fewer-than` complement true, so a zero-review Gather is rejected; `"vacuous"` names the n = 0 case explicitly.
- *A `fold` crash looks like a stall.* It ends in a `failure` leaf (§6, §3.1 point 9).

**Changed in the syntax.**
- `again` is top-level.
- Cohort evaluation is syntax, not a comment.
- Templates read `expansion.item`.
- The count outcomes are one family of forms, `at-least` and `fewer-than`, with exact complements. `at-most` and `"completed"` are gone.
- §2.1's evidence input is live, under one of two exclusive alternatives.

**Stated in the specimens.**
- Visit n+1 waits for both `again` and `previous`.
- `fold` is continuation-only.
- Nested restart, and retry inputs that start absent.
- Exhaustion gives the last draft, not the best one.
- Each feature round re-implements from capture.
- A crash under `of = "approve"` counts as not approving.

**Rendered by `giwri graph`:** loop membership and continuation-only Summons.

**Still for documentation:**
- `state.X` versus slot `X` is legitimate but confusable. Guidance should recommend comments or distinct names.
- `binding`, `access`, `env`, `key`, and `entries` are landed vocabulary for the glossary.
- `max_visits` takes only an invocation argument. A literal budget is §12 Q5.
- There are two outcome families, member selectors (`exit`, `value`) and cohort counts (§4.7), and the glossary should say why.

## 10. Implementation checklist

Phase 0 is complete. Phases 1–9 were **authorized by the owner on 2026-11-08**, after review round 4, for execution by another agent. The semantics are frozen (item 0.5h): implementation follows the reference model where prose and model disagree, and folds into this plan only Major or verdict-changing findings. Before phase 6, run one blind re-review of revision 8.5's Y1 and Y3 paragraphs (§4.8, §5.5) against `instance_recovery.rs` and the dispatch path, per the fold rule; it may run alongside phases 1–5.

The blind Y1/Y3 re-review was completed on 2026-11-09. It found no correctness defect or specimen-verdict change: recovery composes lineage segments using record ownership, and Waking admission finalizes independently on the worker, consistent with the stated need for the shared stop mutex. The required sibling-lineage and forced-interleaving tests in 1.3 remain outstanding.

### Phase 0 — Reference-model spike (authorized 2026-11-07)

- [x] 0.1 Execute `agent-plans/2026-11-07-admission-reference-model-spike.md`. It builds an executable fact-level model of §§4–7 on a throwaway branch. Done 2026-11-07: `spike/admission-reference-model` at `cecb5ecf`; findings in `spikes/admission-model/FINDINGS.md` on that branch.
- [x] 0.2 Fold the spike's findings into revision 4 of this plan. Each finding becomes a fixed rule, or an entry in §12.
- [x] 0.2a Switch the spike's `Config::default()` to the revision-4 rules, and add the revision-4 checks. Re-run every specimen and mutation, and the §11 cases 17–25. Record the results in the spike's FINDINGS.md. Done 2026-11-07: `spike/admission-reference-model` at `abf6cf1c`. F1–F11 are resolved, and six new findings, N1–N6, are recorded in FINDINGS.md §7.
- [x] 0.2b Fold the re-run's findings N1–N6 into revision 5.
- [x] 0.2c Verify revision 5 in the spike. Make the revision-5 rules the defaults, including the N2 launch-or-cancel key and held recovery. Re-run everything, including the N1–N5 cases. Done 2026-11-07: `spike/admission-reference-model` at `65f55013`. N1–N5 are resolved and F1–F11 still hold. No plan specimen is wrongly refused. New findings R1–R6 are in FINDINGS.md §8.
- [x] 0.2d Fold R1–R6 into revision 6: computed scope replaces attachment.
- [x] 0.2e Verify revision 6 in the spike, with every side-branch and attachment case (F2, F3, N1, R1–R3) as the test set. Done 2026-11-07: `spike/admission-reference-model` at `f63576a7` (FINDINGS.md §9). Every case is resolved under computed scope, F1–F11, N1–N5 and R1–R5 still reproduce under their old settings, and no plan specimen is wrongly refused. New findings S1–S5 are in FINDINGS.md §9.3.
- [x] 0.2f Fold S1–S5 into revision 7.
- [x] 0.2g Verify revision 7 in the spike, with the S1–S5 refinements as defaults. Done 2026-11-07: `spike/admission-reference-model` at `652a4872` (FINDINGS.md §10). S1, S3, S4 and S5 are resolved under the defaults and reproduce under `rev6()`. S2 is not resolved as worded (T1), and no plan specimen is refused. New findings T1–T4 are in FINDINGS.md §10.4; two are Moderate, both in §5.2's template sentence.
- [x] 0.2h Fold T1–T4 into revision 7.1. The spike's `rev7_refined()` preset already implements 7.1's template rule (spike `652a4872`) and changes no specimen.
- [x] 0.3 Run review round 3 (§14) on revision 7.1. Done 2026-11-07: comprehension (18 notes) and a blind code-grounded review (2 Major, 5 Moderate, 5 Minor).
- [x] 0.4 Fold review round 3, and the owner's decisions on the walk and previous-visit reads, into revision 8.
- [x] 0.5 Verify revision 8 in the spike: the walk as the resolution rule, equal to the earlier case rules on every specimen; previous-visit reads from non-entry members (§2.5); launch at dispatch with a pre-launch stop check; fenced cancellation on recovery; scope-continuation keys across resume; the template rule. Done 2026-11-07: `spike/admission-reference-model` at `e41b411c` (FINDINGS.md §11). Cases 26–29 and Mo6 hold and no plan specimen is refused. The walk equals the case rules except where it reaches past visit n−1 (U1). New findings U1–U5 are in FINDINGS.md §11.2; two are Major (U2, the per-path uniqueness wording; U4, literal recovery strands a dispatched member), and all five have executable fixes in `rev8_refined()` or the default.
- [x] 0.5a Fold U1–U5 into revision 8.1.
- [x] 0.5b Verify revision 8.1 in the spike: the latest-`P` walk, with U1 as owner-chosen semantics; the required-skeleton classification; dispatch fencing. Done 2026-11-07: `spike/admission-reference-model` at `e3bc45d6` (FINDINGS.md §12, 152 tests). U2–U5 are resolved as worded, and U1 holds as owner-chosen semantics. The U3 construction gives one classification on every specimen, and mutual required readers are refused. The fence terminates every crash case, two crashes included. No plan specimen is refused. New findings V1–V4 are in FINDINGS.md §12.2: two Moderate (V1, an inner member's previous-visit read of an outer loop is accepted but never deliverable; V3, a same-visit read reaches an earlier visit when its alternative bypasses the producer), one Minor (V2, a previous-visit input need not vary for exact reuse), and one Editorial.
- [x] 0.5c Fold V1–V4 into revision 8.2.
- [x] 0.5d Verify revision 8.2 in the spike: the bypass resolution and its `decided` check, the outer-visit refusal, the exact-reuse eligibility, and the cycle-refusal message. Done 2026-11-08: `spike/admission-reference-model` at `3284fd75` (FINDINGS.md §13, 164 tests). V1–V4 are resolved, and fixtures 31–33 hold. The bypass classification is stable on every case, and a bypassed read whose producer may still be running stays refused at the anchor. No plan specimen changes verdict. New findings W1–W5 are in FINDINGS.md §13.2: two Moderate (W1, §4.1's decided rule as worded refuses every downstream previous-visit read, §2.5 included; W2, step 3's "share a loop" misses a non-member reader in the loop's visit, so V3 survives for side branches), two Minor (W3, the bypass clause must mean "in some reachable state"; W4, "feeds its own loop's `again`" must be transitive for fixture 33, which the 0.5b run missed), and one Editorial. W1–W3 have executable fixes in the default or `rev8_2_refined()`.
- [x] 0.5e Fold W1–W5 into revision 8.3.
- [x] 0.5f Verify revision 8.3 in the spike: the upstream-in-visit definition in §4.1 and §4.4 step 3, side-branch and transitive bypasses, and "feeds" for exact reuse. Done 2026-11-08: `spike/admission-reference-model` at `11681037` (FINDINGS.md §14, 173 tests). W1–W5 are resolved, and fixtures 34–36 hold. The literal 8.3 wording (`rev8_3()`, now the default) equals 0.5d's refinement on 79 of 80 specimens. The exception is a new case for step 3's first clause applied to a non-member, which 8.3 handles correctly: accepted and clean, where 8.2 refused it. No plan specimen changes verdict. One new finding, X1 (Minor), is in FINDINGS.md §14.2: "a data read does not count" is wrong for a deterministic gate. In `reuse_data_gate`, an exact-reuse `job` feeds `again` only through `g`'s read of `job.out`, so 8.3 accepts it. Every visit then replays `job#1`, and `g` re-judges identical artifacts. Counting data reads (`rev8_3_refined()`) refuses that case and changes no other verdict.
- [x] 0.5g Fold X1 into revision 8.4. The fix was already run in the spike (`rev8_3_refined()` at `11681037`: refuses `reuse_data_gate`, accepts it with `iteration.number`, and changes no other verdict among 80 specimens), so it needs no further spike round.
- [x] 0.5h **Freeze the semantics** (owner decision 2026-11-08). From revision 8.4 on:
  - A finding is folded into the plan only if it is Major, or it changes whether a plan specimen (§2, §11) is accepted or refused. Each such fold is checked in the spike before review.
  - Every other finding goes to the implementation list in §16 ("Deferred to implementation"), and is fixed in the phase that implements the section it names.
  - Where the plan's prose and the reference model (`spikes/admission-model` at `11681037` or later, default preset) disagree on classification, the walk, scope, or cohort counting, the model is authoritative, and the prose is a defect to fix during implementation. Phase 5's fixtures are generated from, or checked against, the model.
- [x] 0.6 Run review round 4 on revision 8.4, once, per the fold rule: comprehension on the §2 samples with §3.1, and a blind code-grounded review of the sections folded since round 3. Findings are triaged by the 0.5h rule. Done 2026-11-08: comprehension (27 notes) and code review (1 Major, 6 Moderate, 4 Minor, 1 Editorial); folded into revision 8.5, the rest deferred (§16).

**Post-spike amendment, 2026-11-12:** Add executable 0.6 fixtures for all eight three-branch outcome subsets, three-visit selected/excluded/failed recurrence, nested-parent resets, independent classifier settlement permutations, same-producer overlapping `any`, and explicit historical lookup contrasted with guarded inputs. The reference-model specimens pass on the experimental branch, but these **real-binary/durable** fixtures remain unchecked. Include classifier-failure/empty-success distinction and canonical set/reuse witnesses.

### Phase 1 — Tests first (red)

- [ ] 1.1 Write the §11 fixtures as real-binary end-to-end tests against the new grammar. They must fail.
  - Progress (2026-11-28, reconciliation): real-binary tests exist for fixtures 1, 3, 5, 6, 7, 11, 12, 13 and 14, and parts of 4 and 10. Remaining through the binary: 8, 9, the rest of 4 and 10, 15 and 17–37, which are covered in-process, in the scheduler or in validation. The stdout-selected parts wait on value selectors (`DEFERRED.md`). Update (2026-11-29, plan `2026-11-29-value-selector-outcomes-runtime.md`): value selectors run, and the stdout-selected part of fixture 11 runs since a semantic stream's `head` may be a `json-value:` digest (`consumer_value_outcome_execution::a_stdout_verdict_selects_the_outcome`). Fixture 16 (Expansion/Gather) is _(deferred)_ (`DEFERRED.md`, "Expansion/Gather runtime parts of the consumer-admission plan"). Fixture 2 was removed from §11 (owner answer, same entry). See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
- [x] 1.2 Write unit tests for the pure functions. They must fail:
  - DNF normalization;
  - frontier and decision-point computation;
  - loop-forest computation and its refusals;
  - the reachable-state checks, with the spike's mutation cases;
  - count-outcome evaluation and validation for every feasible n;
  - history resolution, rules 1–6;
  - leaf classification.
- [ ] 1.3 Write record round-trip and recovery tests: `AdmissionDecision`, the `LoopVisitKey` with its parent, `GroupResult`, `GroupStop`, `Exhaustion`, schema-2 Gather, the launch, cancel, member stop, and member settlement claims, and `cancelled`. They pin what the reference model does not cover: each family's owning continuation and lineage placement, with two sibling resumes from one frontier never sharing a `GroupStop` (Y1), and no Waking admitted after `GroupStop` under a forced interleaving of the worker's check and the stop (Y3). Force both durable stop/settlement claim orders, crashes around staging, claim, each CAS publication, final admission and delivery, replay after two crashes, corrupt/missing staging, and incompatible merged claims; assert one final record and that cancelled partial output never reaches the CAS, even across a crash.
  - Done except the schema-2 Gather round trip (2026-11-28, reconciliation): owner placement across two sibling resumes for decisions, group results, member claims, group stops, visits and exhaustions; both claim orders; crash cuts at every claim, staging and publication point; contradictory merged claims; partial output across a crash. The schema-2 Gather is _(deferred)_ with the Gather runtime (`DEFERRED.md`, "Expansion/Gather runtime parts of the consumer-admission plan"). See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
- [x] 1.5 Write the topology contract tests (§7.4). They must fail.
  - Golden static documents for every §2 specimen, and golden overlays for the scripted §2.3 round.
  - Byte-identical output across runs.
  - Overlay determinism across completion orders.
  - Every diagnostic names valid node and edge ids.
- [x] 1.4 Inventory every use of the `skipped` disposition and of `upstream_not_activated` (§5.5), and record the decision in this plan.
  - **Inventory (2026-11-09).** Production behavior: `scheduler.rs` creates an Activation before eligibility is known, calls `ActivationDecider::skip` for an ineligible visit, rejects a resumed `Skipped` disposition for an eligible visit, and routes the resulting skipped fate. The CLI decider (`awaken_command.rs`) persists a `TerminalDisposition` with `DispositionDetail::upstream_not_activated` and an `activation_skipped` event; route evaluation can use that terminal detail as a typed route fact. Resume reconstructs the same classification from a terminal record without a Waking result (`awaken_command/resume.rs`). These are the push-scheduler production paths to replace under phases 6–7. `JoinDecisionOutcome::Skipped` is a separate structured join decision, encoded/decoded in `join_decision_record.rs`, tied to blocked-path `TerminalOccurrence`s, validated and reconstructed by `instance_recovery.rs`, and included in provenance and CAS-reference recovery; it is not an attempt disposition, and its records still need historical treatment.
  - **Vocabulary and durable decoding.** `giwri-domain/src/terminal_classification.rs` registers `Disposition::Skipped` and `DetailCode::UpstreamNotActivated` and maps the detail to that disposition. `giwri-engine/src/terminal.rs` defines the absent-evidence detail and canonical detail codec; terminal dispositions and route facts consume it in the CLI. The canonical GatherPopulation schema 1 independently includes `skipped` / `upstream_not_activated` (`docs/gather-population-record-encoding.md`, schema and example); its bytes and decoder compatibility must remain frozen when schema 2 is added. This use is legacy decoding, not a reason for new consumer admission to create a skipped Activation.
  - **Other live surface and tests.** `report` renders skipped terminal dispositions; `why skipped-if`, authored disposition policies, grammar/normalized graph forms, and route evaluation expose skipped as a policy value. Scheduler, CLI, boundary, join-record, recovery, provenance, and route-record tests exercise both historical records and current push-scheduler behavior. Keep targeted codec/recovery tests for historical records; replace tests asserting synthetic skipped Activations, route facts/events, or joins as part of the scheduler/CLI migration. Generic occurrences of the English word “skipped” (for example ignored environment-specific tests or skipped store conformance cases) are unrelated to this terminal vocabulary.
  - **Decision.** Retain the `skipped` disposition and `upstream_not_activated` decoding as legacy vocabulary needed to read and explain existing histories; do not produce either for consumer-declared admission. Preserve old record meanings while replacing the push scheduler's synthetic visits, skipped joins, route facts, and events with non-admission and derived leaves in phases 6–7. Migrate old authored policy/route fixtures and renderers in phase 8, retaining targeted legacy record decoding and recovery coverage. This does not authorize treating a historical skipped Activation as a newly admitted consumer Activation.

**Architecture amendment dependency:** Incorporate [conditional outcome sets and causal eligibility](../docs/conditional-outcomes-and-causal-eligibility.md) into the authored grammar, recovery, control, and result record contracts. Do not copy singleton-outcome examples into the new normalized 0.6 schema; retain historical codec compatibility.

### Phase 2 — Normative documents

- [x] 2.1 Amend `docs/bounded-recurrence-v1-contract.md` per §8. Supersede `docs/control-execution-semantics.md` and `docs/typed-value-flow-design.md` §65.
- [x] 2.2 Update `docs/authored-surface-schema.md`: inputs, outcomes, `when`, loops, state, the reference grammar, groups, the count vocabulary, and the Expansion/Gather contract.
- [ ] 2.3 Specify GatherPopulation schema 2 in `docs/gather-population-record-encoding.md`, keeping schema 1 frozen and readable. _(deferred)_

### Phase 3 — Domain, sandbox, threshold

- [x] 3.1 Add the `cancelled` disposition and the `group_stop` detail code (the cohort unmatched detail codes were retired on 2026-11-26: a cohort with no holding outcome resolves with an empty set). Preserve legacy `outcome_unmatched` decoding **without emitting it for an otherwise valid normal-exit-zero empty label set**; store **canonical authored outcome sets** (not only one outcome) on resolved Activations. New canonical bytes remain gated on real-binary classification and recovery tests.
- [x] 3.2 Add the sandbox `TerminalOutcome` and the helper-protocol stop request: termination, grace, forced kill. Partial output never reaches the CAS.

### Phase 4 — Grammar

- [x] 4.1 Remove `route`, `policy`, `otherwise`, `carry`, `visit.*`, the site `item` key, and Gather `member-outcome`.
- [x] 4.2 Add:
  - `when` with the §4.3 keys, including atomic same-producer outcome-set membership and canonical nonduplicating `any`;
  - `again`, **set-valued** `outcomes`, `optional`, conditional current-occurrence required inputs, and `state`;
  - the three-component references;
  - the `disposition` and `expansion.item` sources;
  - `[ritual.group.*]`, with count outcomes on groups and Gathers;
  - the reserved names.
- [x] 4.3 Bump `giwri_schema` and add its schema-table row.

### Phase 5 — Ritual validation

- [x] 5.1 Replace `derive_edges` and `effective_policies` (`graph_structural.rs:785-896`) with the §5.1 dependency graph and the acyclic skeleton.
- [x] 5.2 Implement loop-forest computation (§5.2), the budgets, the work ceiling, and the nesting limit (§4.4). Choose and document the two constants.
- [x] 5.3 Implement DNF normalization, frontiers, decision points, continuation-only classification, and previous-visit input classification.
- [x] 5.4 Implement the reachable-state analysis (§7.1), the gate-anchored loop rules (§7.2), and the satisfiability checks and coverage reports (§7.3).
  - Done (2026-11-27, PR 157 slice 4): the coverage reports, landed in validation and the static document on 2026-11-25, now have their command, `giwri check` (item 7.2), which was the only remaining part.
- [x] 5.5 Implement group and Gather validation (§4.7–§4.9), and the template rules.
  - Done (2026-11-28, reconciliation): validation and the template rules are in place; runtime enforcement of the 1,000-member population waits on the Gather runtime (`DEFERRED.md`). See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
- [x] 5.6 Implement the exact-reuse restriction on stateless retry (§4.4).
- [x] 5.7 Produce the static topology document (§7.4) from validation's own results, as `giwri-protocol` types with their own version.
  - Progress (2026-11-27, PR 157 slice 7): the definition digest exists. It is the 0.6 normalized-definition identity (`giwri-ritual` `consumer_normalization.rs`), carried as `normalized_definition` in the static document and the runtime overlay (both schema 1, unreleased, changed in place). Remaining: source locations and the location side table (no span-preserving parse). See the decision log's 2026-11-27 slice 7 entry.
  - Still remaining (2026-11-28, reconciliation): source locations and the side table, now owner question 2 of the reconciliation entry (side-table placement against `authored_order_changes_no_byte_of_the_document`). See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
  - Owner decision (2026-11-28): source locations and the location side table are **not needed yet**. Nothing consumes them (no desktop or IDE "jump to definition"; refusals already name key paths). They are not built and not owed. If a consumer appears, emit them as a separate document or flag, so `graph --json` stays byte-stable under formatting edits. Ticked on that basis.

### Phase 6 — Engine

- [x] 6.1 Implement consumer-side admission over settled facts, and the `AdmissionDecision` record and transaction.
- [x] 6.2 Implement loop visits: path identity, admission by visit, decision points and `Exhaustion`, and the per-parent restart. Re-key `LoopVisitKey` and its origins (§5.5).
  - Remaining (2026-11-25): path identity, admission by visit, decision points and `Exhaustion` are implemented and recorded; the per-parent restart is exercised only by scheduler unit tests, not through recorded nested visits; `LoopVisitKey` keeps the landed schema-2 parent-qualified key rather than a §5.5 re-key; resuming a branch with an unfinished visit is refused. See the 2026-11-25 decision-log entry.
  - Progress (2026-11-27, PR 157 slice 1c): resuming a branch with an unfinished visit runs, and the per-parent restart is exercised through recorded nested visits on resume, at a cut after an outer visit and inside an inner visit. Remaining: the §5.5 re-key. The landed key already has §5.5's shape (scope continuation, entry, parent, ordinal), but the landed decoder requires an ordinal-1 visit's scope continuation to be its owner, so an inner loop's first visit minted after a resume names the child continuation, not the lineage's first; and the origin re-key (`LoopVisit` carries via nested exiting visits, F5). See the decision log's 2026-11-27 resume entry.
  - Done (2026-11-28, reconciliation): the §5.5 re-key landed in `11dbe3ef`; a first visit minted after a resume is keyed under the lineage root (`a_first_visit_minted_after_a_resume_is_keyed_under_the_lineage_root`). See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
- [x] 6.3 Implement history resolution (§5.4) in `ResolvedInputSet`, with explicit absences and state selection; add occurrence-qualified guard-proof inputs and negative selection barriers without changing ordinary historical optional reads.
  - Remaining (2026-11-25): positional pins, explicit and guard-proven absences and the four resolution kinds are recorded; state selection and evidence inputs are refused, not implemented.
  - Progress (2026-11-26, PR 157 slice 1a): state selection (`initial`/`previous`, readers pinned to the source fact), evidence inputs with explicit absences, and invocation/project/disposition/stdin/collection values are recorded and resume settled. Remaining: occurrence-qualified guard-proof inputs and negative selection barriers beyond the landed guard proofs, and history resolution across an unfinished (resumed) branch. See the decision log's 2026-11-26 runtime-parity entry.
  - Progress (2026-11-27, PR 157 slice 1c): history resolution across an unfinished (resumed) branch runs — a relaunched Activation reads exactly its recorded pins, and later admissions walk the recovered facts. Remaining: occurrence-qualified guard-proof inputs and negative selection barriers beyond the landed guard proofs; §5.4's "Occurrence-qualified conditional reads" paragraph and the conditional-eligibility document do not say which part of them the landed guard proofs leave undone, so this slice does not guess. See the decision log's 2026-11-27 resume entry.
  - Done (2026-11-28, reconciliation): a guard resolves the classifier and producer of the reader's whole parent-qualified occurrence and never falls back to an earlier visit (`a_selected_branch_that_fails_never_falls_back_to_an_earlier_visit`, `a_nested_guard_is_qualified_by_the_whole_parent_visit_path`); ordinary optional reads are unchanged. See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
- [x] 6.4 Implement groups: `GroupResult`, `GroupStop`, member stop and settlement claims with serialized arbitration, durable private staging and recovery-completable CAS publication, the idempotent stop request, one final record per member, launch checks against `GroupStop`, divergent-claim detection, and `GroupStop`-aware recovery and reclamation. _(2026-11-25: see the decision log's 2026-11-25 fail-fast entry and its review resolution. `AdmissionDecision`, `Exhaustion` and `GroupStop` are reclaimed through their typed decoders.)_
  - Superseded (2026-11-26): the 2026-11-25 partial note that stood here is resolved; concurrent fail-fast, stop and settlement claims, staging, running-member cancellation, claim cross-checks and reclamation all landed, and the `DEFERRED.md` entry is Completed.
- [x] 6.5 Verify the terminal classification contract for **all matching named outcome labels**, successful empty sets, claimed nonzero exits, and unioned outcome-specific slots; encode canonical outcome sets and gate-selector evidence in resolutions/reuse witnesses while preserving historical singleton decoding.
  - Remaining (2026-11-25): classification, schema-4 outcome sets and exit selection evidence are implemented; reuse witnesses are not, because 0.6 exact reuse is refused.
  - Done (2026-11-27, PR 157 slice 1b): 0.6 exact reuse runs. The reuse key binds the canonical exit-selector contract; a classified source is eligible only when its recorded exit re-derives its label set and slots under the requesting contract; a hit substitutes the label set and selecting exit (schema-4 resolution) and records a `ReuseDecision` with outcome witnesses (schema 2). Value-selector outcome sets stay refused when a plan is built (row "value gate selection" below). See the decision log's 2026-11-27 entry.
- [x] 6.6 Remove `RouteDecision`, `EdgeObligation`, and `JoinDecision`. Re-key the dependent families (§5.5), and implement the derived frontier and leaf classification (§6).
  - Progress (2026-11-27, PR 157 slice 2): the derived frontier and leaf classification (§6) are implemented (`ConsumerScheduler::frontier`). The removal and re-key remain.
  - Unblocked (2026-11-27, PR 157 slice 7): 0.6 Rituals are tracked and recorded, and 0.6 runs link to revisions. The removal must keep the 0.5.1 normalizer (document parse and `normalized_ritual_record`) for history: recorded 0.5.1 revisions are verified by re-deriving their identities, and the owner decision of 2026-11-27 forbids re-recording them. See the decision log's slice 7 entry for the remaining 0.5.1 dependencies.
  - Progress (2026-11-28, reconciliation): the removal and re-key landed with the push-model removal (`09b3fe2f`…`a78a90c1`; re-key in `11dbe3ef`). Owner decision 2026-11-28: §5.5's recorded `TerminalOccurrence` is withdrawn, so leaves are derived only, as built. Ticked. See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.

### Phase 7 — Command line

- [x] 7.1 Change `why`, `report`, and `resume` to render admissions, anchors, alternatives, visit paths, groups, absences, and leaves.
  - Progress (2026-11-27, PR 157 slice 2): `report`, `awaken`/`resume` outcomes and `why activation` render admissions, anchors, alternatives, evidence, visit paths, pinned inputs and absences (with resolution kinds and guard proofs), group results, stops and member claims, and §6's derived leaves and claimant classes (`ConsumerScheduler::frontier`; the §6 half of 6.6). Remaining: a `why` question for `Exhaustion`/`GroupResult`/`GroupStop` ids, visit paths in `why graph-instance`, and sibling-lineage coverage through the CLI. See the decision log's 2026-11-27 slice 2 entry.
  - Done (2026-11-28, reconciliation): `why exhaustion`, `why group-result` and `why group-stop` exist; `why graph-instance` now names each Activation's visit path; sibling lineages are rendered as separate branches. See the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry.
- [x] 7.2 Add `giwri graph`, with text and `--format json` output for both the static document and the runtime overlay (§7.4). Add the `giwri check` coverage reports (§7.3), including their JSON form.
  - Done (2026-11-27, PR 157 slice 4): `giwri graph <path>` (static, landed 2026-11-25) and `giwri graph graph_instance:<uuid>` (the `RuntimeOverlay` document, overlay schema 1, one branch per leaf continuation, computed from `report`'s derived frontier and `why activation`'s recorded admissions) under the global `--json` (Y12); `giwri check <path>` lists the §7.3 reports, and its JSON is the static document. Neither document has source locations (5.7). Slice 5 (2026-11-27): the overlay names its definition by the instance's `definition_text` digest (and `ritual_revision` when linked) instead of carrying the static document, which `giwri graph definition-text:b3:<hex>` renders from the store; visits carry only fact-established statuses and each branch its quiescence; `giwri check --strict` and `[ritual.acknowledge]`. Normalized golden overlays remain under 1.5. See the decision log's 2026-11-27 slice 4 entry.

### Phase 8 — Examples and migration

- [x] 8.1 Migrate every example Ritual and fixture, and the landed recurrence and exhaustion tests, including `recurrence_ceiling_closes_the_requested_back_edge_without_a_next_waking` as the unhandled-exhaustion case.
  - Done (2026-11-27, PR 157 slice 3a): all six `examples/` Rituals are 0.6.0; `tests/fixtures/recurrence-exhaustion.toml` and the recurrence, exhaustion, fan-out/join/state, boundary and fractional-outcome CLI tests run on 0.6.0. The 0.5.1 integration coverage that reads routed histories is isolated in `giwri-cli/tests/legacy_routed_history.rs` over frozen copies in `tests/fixtures/legacy-0.5.1/`; the 0.5.1-path unit tests keep their inline Rituals and go with that path in 6.6. Per-test dispositions and the remaining 0.5.1 dependencies are in the decision log's 2026-11-27 phase 8 entry.
- [x] 8.2 Replace the bounded-review example with §2.2, and add §2.3 without its fan-out until Expansion lands.
  - Done (2026-11-27, PR 157 slice 3a): `examples/bounded-review` is §2.2 and `examples/feature-loop` is §2.3 with a static review group. Both gates claim exit codes because value selectors do not run yet (`DEFERRED.md`, "Examples waiting on 0.6 runtime features"). Update (2026-11-29, plan `2026-11-29-value-selector-outcomes-runtime.md`): both examples select their gate labels from JSON verdicts again, as the specimens do; only the fan-out remains deferred.

### Phase 9 — Validation

- [x] 9.1 Run the repository architecture checks, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` (pedantic, per workspace lints), and `cargo test --workspace`.
- [x] 9.2 Run `scripts/coverage.sh`, the duplication ratchet, `scripts/portable-check.sh`, and `scripts/dylint.sh`. Fix all failures.
  - Done (2026-11-28, reconciliation): 9.1 and 9.2 green at `72a206d1`; see the decision log's 2026-11-28 "Checklist reconciliation (PR 157)" entry. 9.3 needs a push, which was not authorized.
- [x] 9.3 Run CI, including the quality preflight and screenshot jobs that a grammar change requires. (CI green on all three workflows, CI, Desktop screenshot and Admission Reference Model, at 686737b3, 2026-11-28.)

## 11. Reference fixtures

For every fixture, assert:
- `AdmissionDecision` anchors and alternatives;
- `ResolvedInputSet` identities and absences, with the resolution kind (§5.4) of each;
- `LoopVisit` paths;
- cohort results;
- terminal leaves.

Vary the completion order, and assert identical admissions and inputs, apart from the timing-dependent inputs listed by §7.3.

Fixture numbers are stable identifiers cited by tests and the decision log. Number 2 (acyclic parity) was removed on 2026-11-28: it compared against the producer-routed engine, which no longer exists.

1. **Repair** (§2.1). Cover:
   - D on success;
   - C under each alternative, receiving the exact A that B consumed and `b.disposition`;
   - the unhandled-crash `failure` leaf with its annotation.
3. **Fan-out without enumeration.** Three consumers of one artifact run in parallel. The producer declares nothing.
4. **Joins.** A fork-join resolves within one cohort. An unprovable join is refused. A stranded sibling is a `blocked` leaf.
5. **Review loop** (§2.2). Cover:
   - visit n+1 waiting for `fold.plan`;
   - `Exhaustion` recorded at `decide`'s settlement, with `fold` not admitted;
   - `report` receiving the final plan;
   - `check` crashing, which gives a `failure` leaf and a `blocked` leaf;
   - removing `report`'s `when`, which is *legal*: `report` becomes a per-visit side branch, and `giwri check` reports it.
6. **Feature loop** (§2.3), with the fan-out replaced by a static group until Expansion lands. Cover:
   - the scripted round;
   - nested restart with fresh budgets and absent previous-visit inputs on `prep#2/plan#1` and `prep#2/implement#1`;
   - `initial` re-selected from `prep#2`'s brief;
   - same-visit resolution, with no stale reports;
   - `escalate` on implementation exhaustion;
   - outer exhaustion as an `exhausted` leaf;
   - crash and resume inside `prep#2/implement#2`, reproducing identical resolved inputs.
7. **Lead-in.** Cover:
   - `fetch → normalize → prepare → review`, where visit 1 waits for `prepare.plan`;
   - visit 2 admitted by `again`, with `why` naming both origins;
   - a lead-in failure, which mints no `LoopVisit` and leaves resolved lead-ins as `blocked` leaves;
   - two lead-in branches AND-joined;
   - a lead-in input read identically on every visit;
   - resume not re-running the chain.
8. **Quiescence.** A claimant made impossible late produces its leaf only then. Handled rounds get no annotation.
9. **Crash and resume.** Cover each point: before an `AdmissionDecision`, after one, mid-join, after an `Exhaustion`, and after a `GroupStop`, where pending and launched members settle `cancelled` and nothing is replayed.
10. **Guardrail diagnostics.** Cover:
    - each refusal in §5.2, §7.1, §7.2, and §7.3, located and naming facts;
    - the exit-rule example in §7.2 (`review` anchored on `implement.work`);
    - removing `split`'s `when`, which makes `implement`'s `again` alternatives non-exclusive;
    - a predicate naming a cohort member;
    - an `any` over independent parallel producers;
    - a non-optional previous-visit input;
    - a timing-dependent optional input;
    - an oversized state space.
11. **Declared outcomes.** Cover:
    - exit 1 giving `resolved`/`fail` with slots read;
    - an unclaimed **nonzero** exit (such as exit 2) giving `execution_failed`, contrasted with an ordinary exit 0 giving `resolved`/`outcomes = []` when common required slots validate;
    - classifier no-match behavior under the [candidate 0.6 contract](../docs/conditional-admission-record-freeze.md): valid exit 0 with no matching labels is successful empty classification; failure, missing required/selector slots, and unclaimed nonzero exits must have **no authoritative set**; preserve the old `contract_failed`/`outcome_unmatched` fixture only as a versioned historical baseline;
    - a missing outcome-specific slot;
    - a stdout-selected outcome;
    - exact reuse substituting the outcome;
    - overlapping labels from one **exit-selector family or value-selector family** co-holding on a resolved result without duplicate admission; a **mixed exit/value family on one classifier is rejected**; independently racing admission alternatives remain refused unless exclusive.
12. **Stateless retry.** An `ok`/`retry` gate. Exact reuse is refused without a varying input, and accepted with `iteration.number`.
13. **Groups without fail-fast.** Cover:
    - the reviewers quorum, including a crashed reviewer;
    - `{ all }` and `{ any }`;
    - a member result that no outcome counts, giving the empty outcome set and excluding every consumer of the group's labels;
    - overlapping outcomes, such as a crash outcome beside a verdict, and a consumer of an overlapping pair admitted once.
14. **Fail-fast group.** Cover:
    - a running suite stopped mid-run and a queued one never started, both `cancelled`;
    - no partial artifact;
    - the same group outcome and body across every permutation;
    - concurrent identical `GroupStop` records;
    - one final record per member, with no launch after `GroupStop`;
    - effect-capable members refused.
15. **Thresholds.** Cover:
    - `tolerate = "2%"` at n = 100, 50, and 10;
    - fractions against full membership when members are cancelled or never started;
    - exact rational boundaries, such as 3 members at 66% and 67%;
    - `at-least` and `fewer-than` complements at n = 0 and at large n;
    - `"vacuous"` co-holding with other outcomes at n = 0, and `at-least "P%"` false / `fewer-than "P%"` true at n = 0;
    - the coverage report for results in neither `stop-on` nor `of`.
16. **Expansion contract** (when Expansion lands). Cover:
    - template marking and admission by site;
    - template inputs through the member anchor;
    - outside reads refused;
    - Gather count outcomes;
    - Gather outcomes refused under a fail-fast group;
    - schema 2;
    - re-expansion per visit.

Cases 17–25 come from the spike. Each has a minimal specimen in `spikes/admission-model` on the spike branch.

17. **Nested continuation-only member (F1).** §2.2's loop placed inside an outer loop is accepted. Under membership closure, `split` without `when` and `review` anchored on `implement.work` reach their intended refusals.
18. **Side branch per visit (F2, N1, R2).** `log` reading `review.notes` has scope `review` and is admitted once per visit; `log2` reading `log.out`, and a tally over a group or Gather of such side branches, inherit scope `review`; the work ceiling counts each at the budget.
19. **Side-branch join (F3).** `sink` joining `log` with `report` is refused by the uniform-lifting rule.
20. **Deep consumer (F4).** An outer fact read only inside an inner loop is claimed, not a `success` leaf.
21. **Nested back-edge lookup (F5).** An outer entry reading an inner gate's notes resolves through the inner loop's exiting visit.
22. **Late member result (F6).** A member that finishes while being stopped has one final record, and no pinned absence contradicts the final facts.
23. **Previous-visit input from `fold` (F7).** It is accepted.
24. **Gated lead-in (F9).** A lead-in stranded by `gate: stop` is a `success` leaf. A lead-in stranded by a crashed co-requirement is `blocked`.
25. **`fold` without `when` (F10).** It is not admitted on a `done` visit or on the final visit.
26. **Coding agent (§2.5).** `code#n` receives `code#(n−1)`'s work and `review#(n−1)`'s notes, and nothing on attempt 1; when attempt n−1 did not review, `review#(n−2)`'s notes; `review#n` receives `code#n`'s work; nested in an outer loop, attempt 1 of every outer round receives nothing from the last round, and `prep.state.work` carries work across rounds.
27. **Launch at dispatch (round 3, M2).** A member dispatched to a worker that is still realizing its Runtime when `GroupStop` is recorded never records a Waking, and gets the final record `cancelled`.
28. **Fenced cancellation (round 3, M1).** A coordinator crash while stopping a fail-fast member: on resume the launched member closes `cancelled { started: true, outcome: unknown }`, the group result is recorded, and the run continues. An `unsafe` fail-fast member is refused at validation.
29. **Resume keys (round 3, Mo5).** A crash after an `AdmissionDecision` and before any Waking; resume under a new continuation does not re-admit, and sees a `GroupStop` recorded before the crash.
30. **Automatic re-Publish refused (round 3, Mo3).** A Publish anchored on a cohort outcome that counts `publish_ambiguous` is refused; a notification Summon on the same outcome is accepted.
31. **Outer earlier visit refused (V1).** `nested_outer_previous`: inner `ic` optionally reads outer `og.notes` and is refused with the `state` message; the same Ritual reading `oe.state.notes` is accepted.
32. **Bypassed producer (V3).** `same_visit_bypass`: on a `g: fail` visit, `m#2` receives `e#1:p` with resolution kind previous visit; the input is classified previous-visit and must be optional.
33. **Exact reuse with a conditional previous-visit input (V2, W4).** `reuse_conditional_previous` is refused; with `p` admitted on every continuing visit it is accepted. The member feeds `again` through a `when` atom, not directly.
34. **Side-branch bypass (W2).** `bypass_side_reader`: a non-member gate in the loop's visit reads a bypassable `p`; it is classified previous-visit and explores with no stale reads or cross-visit joins.
35. **Transitive bypass (W3).** `transitive_bypass` is classified previous-visit and explores clean.
36. **Downstream reads stay accepted (W1).** §2.5's `coding_agent`, its nested and review-context variants, `nested_downstream_reader`, and `mutual_readers` are accepted.
37. **Exact reuse behind a data-reading gate (X1).** `reuse_data_gate` is refused; with `job` reading `iteration.number` it is accepted.

**2026-11-12 targeted closure list (before durable schema freeze):** (1) multi-label cohort member counting; (2) conditional static branch plus Expansion/Gather closure; (3) durable classifier/negative-eligibility proof under crash, divergent continuations, and replay; (4) exact selector and slot validation, including empty sets and claimed nonzero exits; (5) canonical outcome-set and exact-reuse witness encodings. These are *focused* tests and record decisions, not permission to reopen pull/push, semantic opacity, or the execution kernel. The [conditional-admission record contract](../docs/conditional-admission-record-freeze.md) makes the candidate behavior and atomic write boundaries concrete. The [consolidated spike PR #157](https://github.com/cordillera-labs/giwri/pull/157) carries the Rust test specimens; it must pass CI before the corpus counts as evidence. RecordRegistry crash/continuation tests still require real engine wiring.

## 12. Open questions

1. **Coverage strictness.** Should an unclaimed declared outcome of a loop's gate be refused rather than reported?
2. **Continuation-only marker.** Should continuation-only Summons be marked in syntax, rather than only rendered by `giwri graph`? The comprehension reader expected `fold` to run on the final round.
3. ~~**Publish under pull.**~~ Answered by review round 3: it needed the re-Publish guard, now consumer-side (§7.3), and held boundary Activations (§6). Effect attempts are otherwise unchanged.
4. **Grace period.** What is the stop-request grace period, and is it set per Runtime or per group?
5. **Literal budgets.** Should `max_visits` accept a literal integer?
6. **Early cohort decisions.** A monotone threshold such as `at-least 2` is final before every member settles. Should a cohort decide early? The outcome is the same, but latency is lower. Deferred for now: cohorts decide over complete results. Set-valued outcomes (2026-11-26) make early decisions harder, since every declared form must be final, not just one.
7. **Merged launch-or-cancel conflicts.** When records from independent coordinators are merged and both a launch and a cancel claim exist for one member, should that specific conflict reconcile automatically (for example, deterministically by claim identity) instead of stopping projection as divergent claims do today (§4.8, R5)?

Resolved in earlier revisions: the live frontier is derived on demand (rev 2), and quorum and thresholds are allowed for both cohort kinds (rev 2, extended to Gathers in rev 3).

## 13. Non-goals

- Parallel sibling loops, cross-cohort joins, and cross-producer alternatives that are not exclusive.
- An expression language in `when` or outcome selectors beyond the landed comparison vocabulary and the §4.7 count forms.
- Runtime Expansion/Gather in this plan. Only its contract and authored surface are in scope (§4.9).
- Dynamic graph expansion beyond expansion sites. The topology is static and computed at validation.
- Compatibility with push-era Rituals. There is no public release, and the parser is latest-only.
- Replacing GIWRI with a replay kernel or mutable shared workflow state, or selecting a value by recency, completion order, or a "latest slot" lookup (from the merged recurrence plan).
- Making `project.capture` a key/value namespace.
- An IDE graph view, layout algorithms, and streaming overlay updates. This plan defines only the §7.4 documents those depend on.

## 14. Review protocol

1. **Spike first.** The reference model (phase 0) runs the specimens and the review findings as executable cases before any further prose review.
   - Reviewers should treat the spike's §5 decisions, adopted in revision 4, as claims to attack.
   - The spike left five things unmodelled, so review must cover them by reading: ambiguous Wakings and the `held` class; `attempt` and `value` atoms; retries; Publish; and deriving result alphabets.
2. **Comprehension.** Give the §2 samples, with no plan, to a fresh reader to explain. Compare the result against §9.
3. **Blind code review.** Run a blind code-grounded review of §§4–8 against the landed scheduler, records, runtime, and contract.
4. **Re-review every fold,** per the fold rule.

## 15. Merged recurrence plan

`agent-plans/2026-10-10-recurrence-input-dataflow-redesign.md` is merged here and marked superseded. It keeps its comparative research (§5), its alternatives table (§6.4), and its review and decision records (§§11, 13).

**Carried over:**
- `state` and `iteration`, and their shapes (its §3);
- the reference grammar (rules 8–10);
- the lead-in and AND-join (rule 2);
- the loop forest and sequential siblings (rule 1);
- path identity and the `LoopVisit` parent (§6.5);
- budgets and the work ceiling (rule 11);
- routable exhaustion, now an `Exhaustion` fact;
- the iteration-spanning side branch, crash, and resume cases (its §7);
- the non-goals.

**Dropped, because pull control replaces it:**
- value references and the dominance proof (rule 4), now history resolution (§5.4);
- push lead-in edges and obligations;
- exit decisions on route arms (rule 3), now §7.1–§7.2;
- exhaustion arms on route rules (rule 12);
- the skipped entry Activation for a failed lead-in, now `blocked` leaves.

## 16. Change log and review history

- **2026-10-10 to 2026-11-07, recurrence plan.**
  - Three blind reviews found 3/4/4, 2/3/6, and 4/6/6 defects (Major/Moderate/Minor). Most came from bindings that were both pull requirements and push edges.
  - The owner's decisions:
    - the owner-first `<entry>.state.<name>` engine-selected input slot;
    - lead-in chains with an AND-join;
    - sequential and nested loops;
    - routable exhaustion.
- **2026-11-07, revision 1 of this plan.** The owner's decisions, folded in sequence:
  - pull-based control;
  - the gate model: declared outcomes, frontier triggers, and gate-anchored loops;
  - parallel gates and fan-out, with agent gates as ordinary processes;
  - fail-fast concurrency groups with the `cancelled` disposition.
- **Review round 1.** 4 Major, 7 Moderate, and 9 Minor findings, plus about 25 comprehension notes. All were folded into revision 2:
  - DNF frontiers, and exhaustion as a node;
  - same-visit resolution;
  - continuation-only skipping;
  - claims from enclosing scopes;
  - `<producer>.disposition`;
  - exit outcomes in reuse;
  - the helper-protocol stop;
  - schema 2;
  - top-level `again`.
- **Revision 2 additions (owner).**
  - Groups are composite gates.
  - The Expansion/Gather contract.
  - Optional inputs.
  - Monotone thresholds with fractions against full membership.
  - The derived live frontier.
- **Review round 2.** 4 Major, 6 Moderate, and 7 Minor findings, plus 22 comprehension notes. The findings concentrated in cross-loop history resolution and reachable-state reasoning. Every one is folded into revision 3:

| Finding | Resolution in revision 3 |
| --- | --- |
| M1: optional retry inputs create cycles the skeleton refuses | Back-edge inputs are back-edge dependencies, resolved from visit n−1 and absent on visit 1 (§4.4) |
| M2: history leaks stale facts across outer rounds | Resolution never leaves the nearest common enclosing visit, and later-sibling reads are refused (§5.4 rules 3–4) |
| M3: a stranded join sibling counts as a success | The `blocked` leaf (§6) |
| M4: joint-space enumeration refuses every specimen | Reachable-state analysis (§7.1) |
| Mo1: "`again`'s anchor" was undefined | The decision point is the atoms' frontier (§4.4, §5.3) |
| Mo2: the exit rule was ambiguous, and fixture 5 contradicted it | The rule applies to the loops that `X`'s frontier exits (§7.2), and fixture 5 now expects legality |
| Mo2a: cancellation timing leaked into inputs and record bodies | The order-free `{ outcome, n }` body, triggers moved to provenance, member-result-wins merge, and timing-dependent reads optional and reported (§4.7–§4.8) |
| Mo3: stateless retry with exact reuse never re-executes | Exact reuse requires a varying input (§4.4) |
| Mo4: dependence on unlanded surface | This merge (§15), with `LoopVisitKey` re-keyed (§5.5) and contract `:170` superseded (§8) |
| Mo5: a group over an expansion contradicted the landed rule | A deliberate supersession (§8). A group over a site now requires fail-fast, and Gather outcomes take the plain decision (§4.8–§4.9) |
| Minor: thresholds at n = 0, and coverage dependent on n | `fewer-than` complements, `"empty"`, and validation for every feasible n (§4.7) |
| Minor: the ancestor test was too strict | "Decided at the anchor" (§4.1) |
| Minor: `skipped` contradicted itself | It is not produced by admission, and phase 1.4 inventories its uses (§5.5) |
| Minor: the live-frontier classes were incomplete | `admissible` and `held` added (§6) |
| Minor: double counting | The annotation adds no occurrence (§6) |
| Minor: the threshold comment was wrong, and `"completed"` passed `contract_failed` members | `"completed"` removed. Thresholds count named results, and gaps are reported (§2.4, §4.7) |
| Minor: classification mixed exit and value gates | Per-kind classification (§4.2). An unclaimed exit 0 was `execution_failed`; the 2026-11-13 amendment made it a resolved empty outcome set |
| Comprehension: dead evidence input, wasted `fold`, invisible nested reset, five grammars, unmarked template, and the others | §9 |

- **2026-11-07, revision 3 (owner decisions).**
  - The plans are merged.
  - The reference-model spike is authorized as phase 0.
  - Quorum is allowed for both Gathers and concurrency groups. These are distinct mechanisms sharing one count vocabulary, evaluation rule, validation, and result shape (§4.7).
- **2026-11-07, reference-model spike** (`spike/admission-reference-model` at `cecb5ecf`, 53 tests).
  - On every specimen, properties 1–6 and 8 held under revision 3.
  - All nine round-2 mutations and all eight guardrail mutations reproduced as intended.
  - It found 3 Major, 3 Moderate, and 5 Minor defects, all folded into revision 4:

| Finding | Resolution in revision 4 |
| --- | --- |
| F1 (Major): membership not closed under nesting | Members closed under nesting (§4.4, §5.2) |
| F2 (Major): a side branch is admitted many times in one scope | Attachment: at most once per scope and attachment, and the ceiling counts attachments (§4.3, §4.4, §5.2) |
| F3 (Major): consumers of a side branch break rules 2, 3, and 5, and the checker accepted them | Frontier producers resolve to the anchor (rule 0), side branches resolve via rule 3, and the single-attachment join rule is enforced by §7.1 (§5.4) |
| F4 (Moderate): claims missed deeper scopes, and the entry decision's scope was unspecified | Claims in any scope, counted per Activation (§6). An entry's decision is scoped to the parent (§5.5) |
| F5 (Moderate): back-edge lookups into nested loops were undefined | Descend by exiting visits (§4.4, §5.4 rule 1) |
| F6 (Moderate): merge precedence made `cancelled` defeasible | One final record per member, launch checks `GroupStop`, and the group result waits for final records (§4.8) |
| F7 (Minor): two definitions of a decided back-edge input | Decided at visit n's anchor, as in §4.1 (§4.4) |
| F8 (Minor): "leaves `L_P`" had two directions | "Exiting visit", in execution order (§5.4 rule 3) |
| F9 (Minor): `blocked` contradicted its own example | A gate-stranded lead-in is `success`, and the example is narrowed (§6) |
| F10 (Minor): continuation-only meant "not exhausted" | "A continuation follows" (§4.4) |
| F11 (Minor): the timing flag was syntactic | Computed over reachable states (§4.1) |
| Spike decisions 1–11 (semantics the plan left open) | Adopted: `initial` as a visit-1 requirement, the back-edge fixpoint, edge directions, `Exhaustion` scope, per-Activation claims, step order, rule 5 per anchor, group-occurrence key, the scope of the full-membership rule, and the §7.1 abstraction and limit |

- **2026-11-07, spike re-run on revision 4** (spike `abf6cf1c`, 70 tests).
  - F1–F11 are all resolved, and each is still reproducible under its revision-3 setting.
  - No plan specimen is wrongly refused, and state-space sizes are unchanged.
  - Six new findings, folded into revision 5:

| Finding | Resolution in revision 5 |
| --- | --- |
| N1 (Major): attachment did not propagate past a side branch, and a join across sibling loops had no "deepest" visit | Attachment is an inherited set of visits. Summons are per-scope or per-visit, and rules 2–3 and the ceiling key on that (§5.2, §5.4) |
| N2 (Moderate): recovery could cancel a member without a stop, and two writers could write a final record | Recovery cancels only under a `GroupStop`. A launched member with an unknown result is held. For an unlaunched member, launch and cancel compete on its final-record key, which is per-member, not a global lock (§4.8) |
| N3 (Minor): the join rule required one common fact | It requires *some* once-per-visit fact for each joined fact (§5.4 rule 5) |
| N4 (Minor): the ceiling multiplied exits by the exited loop's budget | Per-scope Summons count enclosing budgets only (§4.4) |
| N5 (Moderate): after closure, an outer `again` could name an inner-loop gate | `again` names only gates at the loop's own level, or a directly nested loop's `Exhaustion` (§7.2 rule 1) |
| N6 (Editorial): two stale lines | Fixed (`c2d3ae92`) |

- **2026-11-07, spike verification of revision 5** (spike `65f55013`, 83 tests).
  - N1–N5 resolved; F1–F11 still hold; no plan specimen wrongly refused.
  - Crash-and-recovery exploration of the fail-fast group (11,155 states): one final record per member, no cancellation without `GroupStop`, the group result waits for held members. A held member whose runner never reports keeps the run open for an operator, an expected liveness boundary.
  - Six new findings. Five of the last twelve findings came from one concept, attachment, so revision 6 removes it rather than patching it:

| Finding | Resolution in revision 6 |
| --- | --- |
| R1 (Major): an exit consumer of a nested loop's `Exhaustion` counted as once per scope but ran once per outer visit | Computed scope with lifting: a once fact lifts only while it is a once fact of each enclosing loop, decided by §7.1 (§5.2) |
| R2 (Moderate): consumers of cohort results over side branches inherited nothing | Cohort results, Gathers, and `Exhaustion` are nodes and get computed scopes like Summons (§5.2) |
| R3 (Moderate): a side-branch fact entered a later loop's body through a member | Scope consistency refuses anchoring a member on a fact local to another loop's visit (§5.2) |
| R4 (Minor): rule 1 refused an inner outcome that excludes the inner `again` | `again` atoms must lift to the loop itself (§7.2 rule 1) |
| R5 (Moderate): the launch-or-cancel race made divergent claims routine | Claims register through the existing per-continuation serialization; divergence only on merging independent coordinators, as today; Q7 (§4.8) |
| R6 (Editorial): `again` on nested producers in §4.4; the runner's record read as a second claim | Fixed (§4.4, §4.8) |

- **2026-11-07, spike verification of revision 6** (spike `f63576a7`, 103 tests).
  - Every side-branch and attachment case (F2, F3, N1, N3–N5, R1–R4) is resolved under computed scope; everything else still holds with identical state spaces; no plan specimen is wrongly refused. A divergent launch-or-cancel claim arises only when merging coordinators' records, and changes no final record.
  - About 470 lines of attachment logic left the runtime path; validation gained about 550 lines of per-loop lifting.
  - Five findings, one Moderate, folded into revision 7:

| Finding | Resolution in revision 7 |
| --- | --- |
| S1 (Minor): alternatives lifting to different scopes on one chain were refused | Take the deepest (§5.2) |
| S2 (Moderate): a lifted template input escaped every scope check, and a template's scope was unstated | A template has its site's scope, and its inputs count for scope consistency (§5.2) |
| S3 (Minor): scope depended on derived failure alphabets | Lifting assumes every failure disposition is possible (§5.2) |
| S4 (Minor): exit gating listed only the loop's own gates | Any fact that lifts out of the loop (§7.2 rule 2) |
| S5 (Editorial): an impossible `again` atom read as ungated | §7.3 runs before rule 1 (§7.1) |

- **2026-11-07, spike verification of revision 7** (spike `652a4872`, 117 tests). S1, S3, S4, S5 resolved; no regressions; no specimen refused or rescoped. Findings per spike round: 11, 6, 6, 5, 4, with no Major in the last two.

| Finding | Resolution in revision 7.1 |
| --- | --- |
| T1 (Moderate): S2 fold kept only scope consistency, so the cross-visit template read still passed | Template inputs also count for the uniform-lifting rule (§5.2) |
| T2 (Minor): a template reading a site ancestor (`plan.draft`) was refused | Skeleton ancestors of the site are excluded (§5.2) |
| T3 (Minor): conservative lifting can refuse a sound outer `again` | Accepted cost of S3, stated (§5.2) |
| T4 (Moderate): optional template inputs crossed visits | They count too, including for the decided-at-the-anchor and timing checks (§5.2) |

- **2026-11-07, review round 3** on revision 7.1. Comprehension: 18 notes, the top four about visibility (§9). Blind code-grounded review, aimed at what the spike did not model: 2 Major, 5 Moderate, 5 Minor, almost all where the design meets landed process lifetime, dispatch, Publish rules, and record families. Folded into revision 8 with two owner decisions:
  - **Owner: one resolution rule.** Inputs resolve by the bounded causal walk, "the most recent `P` before me, within my round" (§5.4). The earlier case rules are its consequences. Any loop member may read the previous visit's facts, which a coding agent needs (§2.5). No marker: the model is stated once (§3.1).
  - **Owner: `state` is declared cross-round memory** (§4.4, §2.5).

| Finding | Resolution in revision 8 |
| --- | --- |
| M1 (Major): `held` could never resolve, since the helper dies with its coordinator | After a `GroupStop`, recovery closes a fenced `safe` member `cancelled { started: true, outcome: unknown }`; `unsafe` fail-fast members are refused; `held` narrowed to blocked ambiguities; AR-03 in §8 (§4.8, §6) |
| M2 (Major): launch was authorized by the worker, outside the coordinator lock | The launch claim is recorded at dispatch; the worker checks a stop flag before recording the Waking (§4.8) |
| Mo3: Publish lost its re-Publish guard | Consumer-side refusal; `publish_ambiguous` in the cohort vocabulary; unresolved boundary Activations are held (§4.7, §6, §7.3) |
| Mo4: the re-keying list was incomplete | Evaluated facts and governing `WakingResult` in `AdmissionDecision`; `TerminalOccurrence` stays recorded with new causes; obligations, origins, carries, reclamation, and registration listed; per-family schema bumps, not `CANONICAL_RECORD_SCHEMA` (§5.5) |
| Mo5: keys on a plain continuation broke across resume | Scope-continuation keys (§5.5, §4.8) |
| Mo6: 7.1's template rule was circular | Template inputs come from site ancestors or impossible producers; members are admitted with the site (§4.9, §5.2) |
| Mo7: §7.4 did not fit the protocol and CLI | `PROTOCOL_VERSION` envelope with a document schema number; `CanonicalJson`; `--json`; a span side table outside identity; normalized goldens; a defined snapshot identity; live classes on claimants; recorded resolution kinds (§5.4, §7.4) |
| Minors: retries, alphabets, stop semantics, §8 rows, citations | Today every attempt is final, and a member between attempts closes `cancelled` after a stop; a result-alphabet table; the stop defined by engine-side order, including `--unsandboxed`; five §8 rows; three citations and the bare disposition atom fixed |

- **2026-11-07, spike verification of revision 8** (spike `e41b411c`, 136 tests). Dispatch fencing, fenced recovery, and scope-continuation keys work: every crash case terminates without an operator (0 held terminals, revision 7 had 296), and plain-continuation keys re-admit after resume, as predicted. Over full exploration the literal walk differed from the revision-7 case rules in 74 of 5,278,091 comparisons.

| Finding | Resolution in revision 8.1 |
| --- | --- |
| U1 (Moderate): the walk can reach past visit n−1 | **Owner decision: kept.** The walk returns the most recent fact in the round, even from an earlier visit (§4.4, §5.4, §2.3, §2.5 comments) |
| U2 (Major): "first hit on every path" blocked §2.2's `decide#2` | The causally latest `P` in the history (§5.4) |
| U3 (Moderate): the classification fixpoint did not settle, and had two answers | One construction over the required skeleton, which excludes optional inputs (§4.4) |
| U4 (Major): a dispatched member with no Waking was stranded on recovery | The dispatch claim is the fence; recovery closes it `cancelled { started: false }` (§4.8) |
| U5 (Minor): undeliverable reads were justified as timing-dependent | Refused as undeliverable (§4.4, §5.4) |

- **2026-11-07, spike verification of revision 8.1** (spike `e3bc45d6`, 152 tests). U2–U5 resolved as worded; U1 holds as owner-chosen semantics; the required-skeleton construction gives one classification on every specimen; the dispatch fence terminates every crash case, two crashes included.

| Finding | Resolution in revision 8.2 |
| --- | --- |
| V1 (Moderate): an inner member's read of an outer loop's earlier visit was accepted but never deliverable | Refused, with a message pointing to outer `state` (§3.1, §4.4 step 4, §5.4) |
| V2 (Minor): a previous-visit input need not vary, so exact reuse could replay | Counts only when its producer is admitted under every `again` alternative (§4.4) |
| V3 (Moderate): a read classified same-visit reached an earlier visit when its alternative skipped the producer | The owner's "pure most causally recent" decision applies to every in-loop read: such inputs are classified previous-visit, must be optional, and resolve by the walk; §3.1, §4.1's decided rule, and the §5.4 table now say so |
| V4 (Editorial): `NonOptionalBackEdgeInput` is unreachable | The "add `optional = true`" message comes from the required-skeleton cycle refusal (§4.4) |

- **2026-11-08, spike verification of revision 8.2** (spike `3284fd75`, 164 tests). V1–V4 resolved; fixtures 31–33 hold; the bypass classification is stable everywhere; no plan specimen changed verdict.

| Finding | Resolution in revision 8.3 |
| --- | --- |
| W1 (Moderate): §4.1's current-visit check, as worded, refused every downstream previous-visit read, §2.5 included | The check applies only to a producer upstream in the reader's visit; earlier visits' finality cites §4.4's visit-admission check (§4.1) |
| W2 (Moderate): "share a loop" missed a non-member reader in the loop's visit, so V3 survived for side branches | Defined once: a visit *holds* `M` when `M` is a member or its scope is inside the loop; step 3 uses it (§4.4) |
| W3 (Minor): the bypass clause had an every-state reading that misses transitive bypasses | "In some reachable state satisfying some alternative", with `transitive_bypass` as the example (§4.4) |
| W4 (Minor): "feeds its own loop's `again`" was read as direct only | Defined: through `again` atoms and, transitively, `when` atoms; data reads do not count (§4.4) |
| W5 (Editorial): §4.1's timing rationale; V1's message omitted `initial` | The check is a guard against silently stale reads; the message names `initial` (§4.1, §4.4) |

- **2026-11-08, spike verification of revision 8.3** (spike `11681037`, 173 tests). W1–W5 resolved; the literal 8.3 wording equals the spike's refinement on 79 of 80 specimens, the 80th being a new case 8.3 handles correctly; no plan specimen changed verdict. Per-round findings since revision 8: 5, 4, 5, 1.

| Finding | Resolution in revision 8.4 |
| --- | --- |
| X1 (Minor): W4's "a data read does not count" lets a deterministic gate lock a loop in on replayed artifacts | Any in-loop dependency of an `again` producer on the member counts as feeding (§4.4) |

- **2026-11-08, semantics frozen** at revision 8.4 (owner decision; §10 item 0.5h).

- **2026-11-08, review round 4** on revision 8.4, run once under the freeze. The comprehension reader predicted straight-line previous-visit reads from §3.1 alone; its contradictions were in §3.1's and §2's wording, not the rules. The blind code-grounded review found one Major where new records meet landed lineage recovery, outside what the spike models, and judged the frozen semantics coherent against the code.

| Finding | Resolution in revision 8.5 |
| --- | --- |
| Y1 (Major): new families had no owning continuation, so recovery could not place them in a lineage, and a `GroupStop` could leak across sibling resumes | Every new family records its writing continuation; lineage membership uses it; the causal key keeps the scope continuation (§4.8, §5.5) |
| Y3 (Moderate): the worker's stop check and Waking admission were not atomic | One mutex per group occurrence across stop-and-flag and check-and-admit (§4.8) |
| Y4 (Moderate): §3.1 said "first `P` met", reintroducing U2; prose was ambiguous on a latest `P` that did not write the slot | "The latest `P`"; absent, with no fallback, when it did not write the slot (§3.1, §4.4, §2.3) |
| Comprehension: "earlier" read as wall-clock; "round" and loop membership undefined; the finished-loop bullet contradicted §2.3; §2.5's scenario impossible as shown; `fold`'s exception missing; `.disposition` claimed to reveal staleness | §3.1 points 2, 4, 5 and §2.5 reworded; no rule changed |

Round-4 findings folded beyond the strict 0.5h bar: Y3 (it breaks fixtures 14 and 27's "no launch after `GroupStop`" at runtime) and Y4 and the §3.1 wording (authors read these sections; two sentences each).

- **2026-11-09, Major stop-order correction (revision 8.6).** A code-grounded review found that the physical payload exit cannot be reliably ordered against an engine pipe write through the two-stage helper: completion observation can lag physical exit, while stop delivery can be delayed or blocked. An isolated reference-spike extension at `11681037` modeled physical exit, stop send, relay, publication, and a durable per-member stop claim as separate events. Its targeted tests cover both claim/commit winners, blocked delivery, crash-prefix recovery and redelivery twice, the §2 group's member results, and an optional member-artifact read. The bounded §2 group and §11 pair comparisons preserve their checker verdicts; the claim-first case intentionally makes an artifact absent even when physical exit preceded the claim. An independent review agreed this is a Major execution/artifact correction under 0.5h. It does not establish production registry atomicity, independent-writer merge handling, protocol behavior, or Y3's forced worker/stop interleaving. Exhaustive group crash-dispatch exploration exceeded the spike's 4,000,000-state limit; the targeted group recovery checks are not exhaustive. These remain explicit phase 1.3 and 6.4 obligations. The isolated audit worktree is a reference only and must never be merged.

- **2026-11-09, Major crash-safe settlement correction (revision 8.7).** The landed slot observer preserves candidates directly into the CAS before the separate terminal registry transaction. A crash between those operations defeats revision 8.6's mutex-only arbitration: recovery could cancel a member whose partial output had already entered the CAS. The isolated spike was extended before independent review with durable private staging, a settlement claim, individual CAS publication steps, terminal admission, stop competition, crash prefixes, and missing/corrupt-stage handling. Five targeted protocol tests and bounded §2 group/§11 pair comparisons passed; group crash recovery was not exhaustively explored. The model assumes staged files and manifest survive after their modeled flush; it does not prove real filesystem durability, atomic registry arbitration, reclamation, or cross-store recovery. Revision 8.7 moves the settlement winner to the durable settlement claim after staging and before CAS publication. This intentionally preserves a settlement that reserved first even if its terminal record was not yet admitted when a stop was claimed. Missing or corrupt post-claim staging is held for repair, never converted to cancellation. Phase 1.3 and 6.4 must prove the real storage protocol, Y3, and merge behavior; the audit spike must never be merged.

#### Deferred to implementation

Findings triaged out by the 0.5h rule, with the phase that fixes them.

| Finding | Phase |
| --- | --- |
| Y2: `TerminalDisposition` (`input_conflict.rs:402-408`) has no detail for `group_stop { started, stop key }`; `RecordKind` variants for the claims; the registry is admit-only (`durable_registry.rs:410-440`) | 6.1 |
| Y5: define the scope continuation per scope: root scope uses the GraphInstance root continuation, a visit uses its `LoopVisit`'s, as landed (`loop_visit_record.rs:295, 418, 579-584`) | 6.1 |
| Y6: the §7.4 runtime overlay needs a lineage dimension: one overlay per leaf continuation, or every entry tagged (`report.rs:206-221`) | 7 |
| Y7: §7.4 encoding vs `MachineEnvelope` (`execute.rs:960`) and `CanonicalJson` having no `Serialize`; say which bytes goldens pin | 7 |
| Y8: §4.8's list of final-record writers omits the coordinator's pre-launch cancellation and mismatches the recovery cases; make the launch claim body key-only so re-dispatch is idempotent | 6.4 |
| Y9: wording: "every entry's `again`" in §4.4 step 1; §5.3's redundant "not previous-visit inputs"; §4.1's "final record" for non-members; X1's "whose outcome feeds" | 5 |
| Y10: step 4 refuses an inner read of an outer producer that is bypassable in the current outer visit; check the V1 message against the model | 5 |
| Y11: §7.4 static document for a refused Ritual, and edge-id definition | 7 |
| Y12: phase 7.2 says `--format json` (it is the global `--json`, `cli.rs:34`); phase 1.5 listed before 1.4; `waking.rs:1286` constructs, not writes, the `WakingResult` | 7, 1 |
| Comprehension: undefined terms (Activation, Waking, decision point, exits, `why`, `giwri check`); `slots` on outcomes; `"stopped"` missing from §3.1(8); group disposition fields; undeclared exit codes; `input_conflicted`, `group_outcome_unmatched`; percentage rounding; `fold` crash outcome; the decision point of a multi-producer `again`; whether an entry's `when` applies after visit 1 | 2 (normative documents) |
| Implementation: provisional percentage parsing had a finite precision limit; resolved by exact decimal comparison without that limit (tests cover long fractions and large membership) | 4, 5 |
| Implementation: schema-2 cancellation detail names an execution-specific stop key while semantic GatherPopulation excludes observation identity; reconcile exact semantic and manifest encoding without changing admission or counting | 2.3, 6.4 |
| Implementation (superseded 2026-11-13, an unclaimed exit 0 is now a resolved empty set): an unclaimed exit 0 is `execution_failed` (§4.2), but `nonzero_exit` asserts a nonzero status; the registry now has `unclaimed_exit` with typed exit-code evidence, to be emitted and versioned during engine integration | 3.1, 6.5 |
| Implementation: the reference model's cohort `evaluate` selects the first `stopped` or `empty` outcome even when several are declared, so its validation does not report those duplicates as overlaps. This differs from §4.7's general pairwise-exclusivity wording; no §2 or §11 specimen verdict is known to change. Follow the model under 0.5h and revisit the ambiguity during cohort implementation. **Dissolved 2026-11-26:** cohort outcomes are set-valued, so nothing is chosen ([set-valued cohort outcomes](2026-11-26-set-valued-cohort-outcomes.md)). | 5.5 |
| Implementation (resolved 2026-11-29, decision log, by existing law): validation refuses a selector reading any outcome's specific slot (`gate_validation.rs`), and an absent selector source is `contract_failed` `slot_missing`, never an empty set (record-freeze §1). §4.2 does not say how a value gate selects outcomes when a selector reads a slot that is outcome-specific to a different outcome, or how an absent selector source is classified. The fact-level spike does not model value selectors; the §2 examples use common selector slots, and no §11 specimen is known to change verdict. Resolve the availability and failure rules when implementing value gates. | 5.4, 6.5 |
| Implementation (resolved 2026-11-27, decision log): outcome-bearing exact reuse needs pinned gate-selector compatibility. The current ActivationPlan and ReuseKeyBody carry no outcome selectors or definition digest, so otherwise identical commands with different gates have the same key. Outcome-bearing reuse remains disabled until the key and plan include the gate contract, source WakingResult evidence is verified in the appropriate lineage, and selection evidence is propagated and checked. | 6.5 |
