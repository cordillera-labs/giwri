# Plan review process (`plan-review/1`)

This document is the process contract for reviewing an implementation plan under `agent-plans/`. It is written for a capable reader of any kind — a person, an agent, or a service — and it names no tool. The mechanical half of the process (the immutable round record, its schema, and the verifier that re-derives every claim a round makes) is described in [`README.md`](README.md) beside this file.

## Versions: process and record

Two version strings govern one review round, and every round record carries both:

| field | value | what it names |
| --- | --- | --- |
| `process` | `plan-review/1` | this document: the steps, the lifecycle, the verdict rule, the layout rule, and the convergence assessment |
| `schema` | `plan-review-round/1` | `round.schema.json`: the shape of one round record |

`plan-review/1` is carried by exactly one record shape, `plan-review-round/1`. The record carries the convergence assessment (`assessment`) and the reviewer tier (`reviewer.tier`), and its `plan.review_content_hash` covers the plan above its `## Review history` heading, which is exactly what the executor reads.

A later record revision (for example the candidates recorded in the README) may still serve `plan-review/1` if the steps below are unchanged. A change to the steps, the lifecycle, or the verdict rule that keeps every existing record valid keeps the `process` value. A change that would invalidate an existing record is a new `process` value, even if the record shape survives. A verifier refuses any pair it was not written for rather than reading a newer contract as if nothing had changed; it never guesses.

## Inputs

One review round receives:

1. one plan under `agent-plans/`;
2. one exact repository/project snapshot containing that plan and the evidence the round may cite;
3. all earlier immutable round records for this review line, if any — the whole `.review/` directory, not only the latest file;
4. the repository's authoritative document index and instructions (`CLAUDE.md` / `AGENTS.md`, `docs/`).

Under the shell/manual form of the process an exact snapshot is a full 40-hex Git revision. Under the later GIWRI-native form the authoritative reviewed bytes are the GraphInstance's immutable `project.capture` input; a Git revision is then secondary provenance, attached only once its correspondence to the captured state has been proven, never inferred from the current worktree.

## One round

1. **Read the plan in full.**
2. **Read the authoritative documents** the plan's `Consumes` line names and the relevant index entries. The plan is not authoritative over `docs/`; where they disagree, the document wins unless the plan explicitly proposes a correction to that document.
3. **Verify material factual claims** about the repository against the exact snapshot. Do not accept a claim because it is plausible.
4. **Reconstruct the outstanding finding state from all prior rounds.** Do not inspect only the immediately previous round: a reopened finding remains open until a later round explicitly closes it.
5. **Re-examine every outstanding finding** against the revised plan before producing new findings.
6. **Produce new findings.** A finding is one concrete defect: a factual error, a contradiction with normative architecture, a missing case, an unstated assumption, an invariant break, a scope leak, a missing test, an impossible checklist item, or similar. Each finding carries inspectable evidence (see "Evidence" below). A concern without adequate evidence is a `question`, not a finding.
7. **Recommend a disposition for each new finding**: `fix`, `reject`, or `defer`, with reasoning. This is the reviewer's recommendation, not proof that the maintainer has accepted it.
8. **Record lifecycle transitions** for previously open findings — `resolved`, `reopened`, `rejected`, or `deferred` — with evidence and, where relevant, the actor or source of the decision. A reviewer may confirm a fix as `resolved` or reopen it; a maintainer's decision to reject or defer a finding is recorded as a transition, separately from the reviewer's original recommendation.
9. **State the round verdict**:
   - `converged` when no `blocking` or `should-fix` finding remains open or reopened, and the round introduces and reopens no `blocking` or `should-fix` finding. `minor` findings do not prevent it: the round may introduce, leave open, or reopen them;
   - `findings` otherwise.

   Return `converged` whenever its conditions hold. A `findings` verdict over `minor` findings alone is still a valid record, but it asks for a round the line does not need.
10. **Check the plan's layout** against the separation rule below: strip the `## Review history` section and read what remains as a guided execution plan. Any review residue outside that section — a finding id, a round number, a probe or record name, a "superseded" narrative, a checklist note that points at the history — is a finding like any other, because it is what the eventual Ritual's mechanical strip will leave behind.
11. **Append the convergence assessment** described below. It is a reading of the whole review line, not a verdict about this round, and it is what tells the maintainer whether another round is the right next step at all.

### Rounds 2 and later: the brief

The brief for round 2 and every later round names three things, and the reviewer works from them rather than from a fresh read of the whole plan:

1. **The diff since the previous round.** The change between the revision the previous round reviewed and the revision under review. A reviewer reads that diff in full, and re-reads the rest of the plan only where the diff touches it.
2. **The open findings.** Every finding that is open or reopened, reconstructed from the whole line (step 4). Each is re-examined (step 5) before any new finding is raised.
3. **The recorded findings, by id, class, and location.** A reviewer never repeats a recorded finding. A defect that an earlier finding already names is a transition on that finding (`reopened`), not a new one.

Each new finding names its bug class in `class`: a lowercase hyphenated slug for the kind of defect, not the instance (`missing-case`, `double-homed-definition`, `unstated-assumption`). The class is what lets the next fold close every member of it (see "Between rounds") and lets the verifier warn when a new finding repeats the class and location of a recorded one. A finding raised against a class that is already recorded at the same location is a sign that the previous fold closed an instance, so the reviewer says so in the finding rather than restating the defect.

### Evidence

Every finding and every closing or reopening transition carries evidence of one of three kinds:

- `source` — exact `path`, `line`, and `quote`; checked mechanically against the reviewed snapshot.
- `doc` — exact `path`, `section` (a heading), and `quote`; both the heading and the quoted text are checked against the reviewed snapshot.
- `command` — reproducibility evidence: the `command` run, the `observation` claimed, and optionally a retained `artifact` path. It is recorded and structurally checked, never executed by any verifier, and it is explicitly weaker than a mechanically checked repository quote.

Reviewer identity (`reviewer.kind`, `reported_agent`, `reported_model`) is asserted metadata. Only recorded GIWRI execution evidence (a Waking) is stronger, and a Waking proves that GIWRI authorized and observed one payload attempt — not which remote model service actually answered.

The record carries `reviewer.tier`, `high` or `mid`, relative to the project's own dispatch policy: `high` is the reviewer class the project uses when a plan needs its strongest review, and `mid` is its ordinary reviewer. It is asserted exactly like `reported_model` — the reviewer, or whoever writes the candidate, states it, and nothing verifies it. A consumer may cap it with its own trust configuration: the effective tier is the lower of the asserted tier and the tier the consumer grants that reviewer identity.

### Severity

Every finding carries one severity. The round that introduces the finding sets it, and it never changes. A transition carries no severity.

- `blocking` — the plan, executed as written, produces a wrong result, breaks an invariant, or cannot complete.
- `should-fix` — the fix changes behaviour, a test, a checklist item, or a decision, but the plan still executes to a correct result.
- `minor` — the fix changes no behaviour, test, checklist item, or decision. Examples: wording, sentence length, a pronoun, a cross-reference, formatting.

### Finding lifecycle

A finding id is introduced once, in the round that first reports it (`r<round>-f<n>`), and is never reused. It then transitions over the whole history:

```text
new finding -> open
open        -> resolved | rejected | deferred
resolved    -> reopened
rejected    -> reopened
deferred    -> reopened
reopened    -> resolved | rejected | deferred
```

A reopened finding is outstanding again under the same id until another closing transition appears. A round transitions a given finding at most once. A finding may *recommend* `defer`; the history does not treat it as deferred until a transition records that decision.

A `converged` verdict is valid when three conditions hold after the round's transitions. No `blocking` or `should-fix` finding is open or reopened. The round introduces no `blocking` or `should-fix` finding. The round reopens no `blocking` or `should-fix` finding. A `findings` verdict is valid whenever any finding of any severity is outstanding or new. A `findings` verdict on a round with nothing open and nothing new is a disagreement the verifier reports.

**Open minor findings carry forward.** They stay recorded as open, and they do not hold the line from converging. The author folds them with the plan's next substantive change. The round that reviews that change closes them through transitions, as for any finding. A change made only to fold minor findings would cost a round and change no behaviour, so it waits for a substantive change. A converged round over open minor findings certifies the snapshot it reviewed, and freshness compares against that round as for any converged round.

## Between rounds: addressing findings with options, a recommendation, and its reason

The round steps describe the reviewer. The work that happens *between* rounds — the plan author folding the findings back into the plan — is where the process has been observed to be weakest, so it is an explicit requirement rather than an implicit one.

For every finding that is open or reopened at the start of a fold, the responder must, **before editing the plan**:

1. **Verify the finding's premise against the exact snapshot.** Reviewers are wrong too. A finding whose premise fails is answered with a `rejected` transition citing the contrary evidence, not with an edit.
2. **Enumerate the options**, including at minimum: the reviewer's proposal; at least one materially different way of resolving the defect; and explicit `reject` or `defer` where either is defensible. One option is not a choice.
3. **Recommend one option and state the reason it is the best fit**, grounded in the things this repository actually decides by: the GIWRI domain model (immutable causal fact graph, identity-preserving union, derived projections), the architecture the plan sits inside and the authoritative documents that govern it, the intended use of the surface being changed, and the engineering philosophy in `CLAUDE.md` and `docs/engineering-rules.md` (one canonical implementation, tests before replacement, measured rather than assumed, decentralized and parallel operation favoured). "It is the smallest edit" is a reason only when smallness is what the situation calls for.
4. **State the class of inputs the finding belongs to, and apply the option to every member of that class in this fold**, not to the cited instance alone. A finding that names one spelling of a construct (one AST shape that reads a value, one rendering of a character, one await point on a lifecycle) is evidence about the class. A fold that closes the instance leaves the reviewer to name the next member in the next round. Enumerate the class as a table in the plan with one test row per member. Then **check the chosen option against the neighbouring plans and the other open findings** before applying it. A fold that resolves one finding by moving a definition can double-home it in a sibling plan or contradict a fold two findings later.
5. **Apply it, then record the transition** with the evidence the reviewer will need to confirm it.

The requirement is empirical: in the series that produced this process, five of six blocking findings in one round were second-order defects introduced by the previous round's fixes. Fixes chosen as "the first thing that closes the finding" are how a review series grows instead of converging.

**Not yet carried by the record.** The round schema has no field for the responder's options and reasoning: a transition carries `state` and `evidence` only. Until a record revision adds one (the `response` candidate in the README), the fold reasoning lives in the plan's own revision note and in the change description that carries the fold. Do not look for it in the round file.

## Plan layout: the review history is one strippable section

A reviewed plan has two audiences with different lifetimes. The executor — the agent that eventually runs it, and the Ritual that will run it after that — needs a guided execution plan: design as settled conclusions with the measurements that justify them, non-goals, and a checklist. The maintainer and the next reviewer need the process record: which finding produced which sentence, what was tried and superseded, where the probes and round records live. The second audience's material must not be interleaved with the first's, because the Ritual strips it mechanically and cannot repair prose that leans on it.

The rule, checked at round step 10 and enforced by the verifier:

- The plan's last top-level section is `## Review history`, and there is exactly one. Everything a reviewer or fold needs to say about *how the plan got here* lives there: round entries, folds, finding transitions, a provenance map from finding to design sentence, the narrative of superseded routes, the location of probes, spike reports, and pre-fold snapshots.
- Above that section the plan reads as a normal guided execution plan. Design paragraphs state the rule and the measurement that justifies it, not the round that found it. No finding id, round number, probe label, record path, or "see Review history" appears there.
- Checklist items are reference-free anywhere in the file: a ticked item may carry a short completion note (date, the number it produced, the section that now holds the outcome), never a finding id or a pointer into the history. A deferred item carries `_(deferred)_` and a `DEFERRED.md` entry, as `CLAUDE.md` already requires.
- A spike that is part of the plan (authorized, run, its results folded) is design, not history: its outcome table stays above the cut; the story of why it was needed and what it overturned goes below.

A plan that reads correctly only with its history attached is not converged. The verifier's residue lexicon is deliberately narrow — finding and question ids, round references, review-record and scratchpad paths, and the section's own name — because it catches what the mechanical strip would leave behind, not every stylistic lapse; a plan failing it fails verification with the offending line. The verifier applies the lexicon to the snapshot of every converged round and to the current plan; a round that returns findings may review residue, and reports it as a finding.

## Convergence assessment

Convergence is a property of the review line, not of one round, and "the blocking count went down" is not enough to claim it is approaching. The assessment appended at step 11 names the signals so that the maintainer's decision is made over the same evidence each time:

| signal | how to read it |
| --- | --- |
| **Blocking findings per round** | Should fall monotonically. A plateau or rise after the second round is the strongest non-convergence signal. |
| **New findings per round, all severities** | Should fall towards zero. A steady rate means the plan keeps presenting new surface faster than it is being pinned down. |
| **Second-order share** | Fraction of new findings whose evidence cites text introduced by the previous fold. Above roughly half, the folds themselves are the defect source and the response-options requirement is not being met. |
| **Checklist item count per round** | Should stabilize. Monotonic growth is a plan that is being *designed* under review rather than *reviewed*, and is the signal to split it. |
| **Premise failures** | Findings whose premise the fold disproved (`rejected` transitions). A rising count means the reviewer is not reading the snapshot; a count of zero for several rounds means it is. |
| **Findings per decision** | Findings, across rounds, whose evidence anchors on one design decision. Three or more against one decision is the signal that the decision, not its implementation, is under review — see "What a reviewer must not do". |
| **Same-class findings across rounds** | New findings whose evidence names another member of a class a prior finding already named. Two consecutive rounds is the signal that folds are closing instances, not the class. Second-order share does not catch it (the fold did not introduce the text), and findings per decision does not either (the decision is sound; its coverage is incomplete). |
| **Mechanism added per fold** | Count the mechanisms a fold adds to make a *prior* fold safe: a guard, a re-route, an exemption, a marker, an accepted residual. Two consecutive folds that add rather than remove say the design is accreting machinery to defend a shape, and the next round will review the machinery. This is not `findings per decision`: no single decision need be accreting for the design as a whole to be. |
| **Unmeasured premises carried forward** | Findings or questions that keep reopening because they turn on something nobody has measured. Any non-zero count is the spike-branch trigger below. |

From these signals the assessment recommends exactly one of:

- **another round** — signals falling, second-order share low;
- **question the decision** — a decision is accreting findings; the next round's brief names it and asks for the simpler rule or for deletion, not for another patch;
- **close the class by construction** — same-class findings for two rounds; the next fold closes the whole class, and prefers a construction in which the wrong state cannot be represented over a check that catches it (see "Closing a class by construction" below). Where only a check is possible, the fold enumerates the class as a table with one test row per member, each row able to fail, and the next round reviews the enumeration for completeness rather than probing for the next member;
- **split the plan** — item count growing; each slice then gets its own review line and the parent keeps only the design decisions the slices consume (slices of roughly thirty items have worked);
- **spike first** — an unmeasured premise blocks the fold;
- **verify** — a finding turns on a claim about the tree that the plan text cannot settle; the next round is a verification round, below;
- **simplify** — mechanism added per fold for two folds; the next round's brief asks the maintainer for the simplest answer that fails closed, and names what that answer would delete, rather than asking for another guard;
- **freeze and execute** — converged, including a line whose only open findings are `minor`; those carry forward to the next substantive change;
- **stop / Vigil** — budget exhausted, or a disagreement the loop cannot resolve.

The recommendation is the responder's; the maintainer decides. The round record carries it as `assessment`, one of `another-round`, `question-the-decision`, `close-the-class`, `split-the-plan`, `spike-first`, `verify`, `simplify`, `freeze-and-execute`, or `stop` (the last for **stop / Vigil**). The "by construction" wording is guidance on how to close a class, not a different recommendation, so it shares the token `close-the-class`. The verifier checks that the value is one of these and relates it to no other field: the assessment is advisory.

The scope of a review line is fixed at its first round. A component that joins the reviewed plan after the first round starts its own review line with its own first round. The signals above read a line as one object, and a component added mid-line puts first-review findings into a round the table reads as non-convergence.

**What the tooling derives, and what it does not.** The verifier's `--assess` mode prints, per round, the new-finding count, the blocking count, the premise-failure count (`rejected` transitions), the open count after the round, and the recorded `assessment`, as reporting only — a rising number is a signal to a person, never a verification failure. Second-order share needs an attribution the record does not carry (which fold introduced the cited text), and the checklist-count trend is a property of the plan at each snapshot rather than of the round; both are read by the reviewer by hand until a record revision adds the `introduced_by` candidate noted in the README.

## Closing a class by construction

**A fold closes a class by making the wrong state unrepresentable, and falls back to a check only where it cannot.** A check is a second artifact that has to keep agreeing with the thing it checks; a construction is the thing itself.

The difference is not theoretical. corpbook held both forms of the same property at once. A lint rule reported a call that could reach a cookie write without answering its fault, and a module boundary made the raw call unexported so no call site could receive a fault as a denial at all — the compiler decided it. When the module boundary landed, the lint rule stopped matching anything and kept passing: its own fixtures carried no import, so its suite stayed green, and nothing said the guardrail was inert. The construction could not fail that way, because there was no second artifact to fall out of step.

So the fold prefers, in order: a shape in which the wrong state cannot be written (a private binding, a discriminated union with no unchecked arm, a required argument whose type is a literal the author must state); a shape in which writing it fails to compile; and only then a check that reports it. Where the fold lands on a check, the plan says why the construction was not available, because that sentence is what a later round reads to know the class is closed as tightly as it can be.

**A check that can silently stop checking carries its own test that it still matches.** The lint rule above needed one fixture that violates it for real — the actual import the rule anchors on, not a synthetic shape — because a rule whose baseline is zero reports zero whether it works or not.

## Verification round: settling a claim about the tree

A plan describes code. The review reads the plan, so a finding whose premise is a claim about behaviour three files away from anything the plan contains cannot be settled by reading either of them.

This is a different failure from the `premise failures` signal. There the reviewer has not read the snapshot. Here the reviewer has read it correctly and reasoned about a tree it was never shown.

A **verification round** is a round whose brief is a list of claims rather than an invitation to find things. The brief names each claim and says which claims are load-bearing. It states what prior rounds settled, so the round does not re-derive them. The response states **how** each claim was checked: the file and line, the command, or the probe.

The output is a verdict per claim: held, did not hold, or could not determine. A claim that did not hold reopens every finding that rested on it, as a `reopened` transition. A claim that nobody could determine becomes a spike, below.

The round record has no field for per-claim results. A verification round is recorded as an ordinary round, with `assessment` stating the next step as for any round. A claim that did not hold becomes a `reopened` transition or a finding, and the per-claim results go in the round's `notes`.

## Spike branch: settling a premise by measurement

Some findings cannot be resolved by reading. A claim about how a kernel mechanism composes, what a runner's fetch actually does, or whether a profile transition preserves isolation is true or false in the machine, and no amount of re-review moves it.

When a finding or the convergence assessment identifies an unmeasured premise, the responder proposes a **spike** as a bounded checklist slice: the questions it must answer, the mechanism it will exercise, the form its evidence takes (today `command` evidence with retained output; later Waking evidence), what it must *not* do (no production code path change, no plan execution beyond the slice), and the plan items whose wording depends on the answer. The spike runs on its own branch or worktree, produces its measured table, and the **next review round consumes that table as evidence**: findings that turned on the premise are closed or reopened against the measurement, and the plan items it named are rewritten from it before the round begins.

Approval of a spike is a maintainer decision, distinct from authorizing the plan: a spike is authorized work, and this repository's planning rule is that plans are proposals until explicitly authorized.

```text
review(Pn) -> assessment: unmeasured premise
          -> Vigil (today: the operator): approve spike?
                yes -> spike slice on branch -> measured evidence (immutable)
                       -> fold items named by the spike -> immutable P(n+1)
                       -> revenant review(P(n+1), evidence)
                no  -> fold without it, finding stays open or is deferred with reason
```

**Not yet carried by the record.** A spike proposal has no field of its own in the round schema. Record it as a `question` whose `summary` states the premise and whose `context` states the proposed spike; the `resolution: spike` candidate in the README is where a record revision would give it a place. Nothing here changes round semantics: a spike's output is evidence, and the round that consumes it is an ordinary round.

## Convergence and automated budget

Convergence, not round count, is the success criterion. A review converges when no `blocking` or `should-fix` finding is outstanding and a fresh pass finds no new one. Open `minor` findings carry forward (see "Finding lifecycle").

**One clean pass stops the line.** A reviewer is not deterministic: corpbook ran the same reviewer twice over one unchanged revision and got no findings in the first pass and three blocking findings in the second. A single clean pass is therefore weaker evidence than it looks, and it does not prove the plan is finished.

It is still the stopping point, because further rounds are not free. A reviewer with nothing left to find does not return nothing; it returns something, and what it returns is increasingly a hallucinated premise or a design elaboration nobody needs, which the next fold then builds machinery to satisfy. That is the `mechanism added per fold` signal arriving from the other direction. A line that reaches a clean pass has already answered its blocking findings in the rounds before it; the marginal round after that buys a `minor` and risks a blocking finding that is not true.

So **the first clean pass ends the line.** Where the maintainer wants more assurance than one pass gives, the answer is a verification round against the claims that matter, not another open-ended round: a bounded question set converges where an invitation to find things does not.

Automated recurrence must nevertheless have a hard operational budget. The tentative initial automated ceiling is **10 review rounds** before a Vigil/operator handoff. Ten is an empirical safety default, not a semantic threshold: a plan that has not converged after ten automated passes is likely to contain a deeper architectural problem, an unresolved disagreement, or a defect the loop cannot repair productively.

```text
not converged after 10 automated rounds
    -> stop autonomous recurrence
    -> Vigil / human review
    -> operator may revise architecture, grant another bounded budget,
       defer/reject the plan, or stop
```

A lower, earlier signal applies to a line of three rounds with none converged. The verifier prints the note "round cap reached: is the approach wrong?", and add-round denies round 4 and later unless the maintainer passes `--override-round-cap` with a reason, which the round file records. The note leaves the exit status unchanged, and a line opened before 2026-11-22 is grandfathered (see the README, "Round cap"). The reviewer's and the maintainer's question at the cap is the one in "What a reviewer must not do": whether the decision, not the wording, is the defect.

Reaching the ceiling never means "round 10 implies approval" and never mechanically rejects the plan. The ceiling is expected to become a typed Ritual argument (`max_review_rounds`, default 10) once Ritual arguments exist; the README records that direction.

## Recurrence is ordinary immutable dataflow

The automated loop does not need mutable review-history state. Each review pass consumes the current immutable project state and the whole `.review/` directory of finalized rounds as explicit immutable inputs, produces a candidate, and a trusted finalization step turns the candidate into the next immutable round file. The `current project state` input is always an explicit immutable value: an automated revision step produces a new immutable tree, and if recurrence pauses at a Vigil and a person edits the mutable host project, recurrence resumes only after an explicit Capture observes that revised state. No pass discovers mutable host state ambiently, and no pass reads only the latest round — a payload handed only the last file would have hash links it cannot resolve.

```text
automated path
    review(P1) -> revise -> immutable P2 -> revenant review(P2)

Vigil/human path
    review(P1) -> Vigil -> human edits mutable host project
                       -> explicit Capture -> immutable P2
                       -> revenant review(P2)
```

The authored syntax by which a revenant Summon refers to values produced on prior visits is owned by M8 together with bounded recurrence and Vigils; this process requires only the semantics above.

## What a reviewer must not do

- rewrite the plan instead of reviewing it;
- approve on style;
- turn unsupported speculation into a finding;
- raise findings about an explicit non-goal unless the non-goal itself creates a defect;
- cite evidence it has not read;
- claim remote model or authentication provenance more strongly than recorded execution evidence supports;
- **harden a decision it should have questioned.** A finding of the form "your mechanism for X has gap Y" is only sound if X should exist. Before raising the third finding against one decision, the reviewer asks whether the decision is the defect: what purpose the surface serves, whether the repository already answers the same question elsewhere by a simpler rule, and whether the accumulated mechanism is proportionate to what it protects. A reviewer who sees a decision accreting findings round over round raises **one** finding — "this surface should not exist; here is the simpler rule the repository already uses" — with the accretion itself as evidence, in place of another patch.

## Process elements the round records carry, and those they do not

So that a reader does not look for fields that are not there:

| process element | where it lives today | record candidate (see README) |
| --- | --- | --- |
| convergence assessment (round step 11) | **carried by the round record** as `assessment` | — |
| reviewer tier | **carried by the round record** as `reviewer.tier` (asserted) | — |
| per-claim results of a verification round | the round's `notes` | per-claim result shape |
| responder's options, chosen option, and reason (between-rounds requirement) | plan revision note and the change description | `response` object on closing/reopening transitions |
| second-order attribution (which fold introduced the cited text) | read by hand | `introduced_by` on a finding |
| spike proposal and its resolution | a `question` with `context` | `resolution: spike` on a question |
| optional spike-approval Vigil | the operator, out of band | M8 Vigil design input |
| checklist item count per round | counted by hand from the plan at each snapshot | derivable from the plan, not the round |
