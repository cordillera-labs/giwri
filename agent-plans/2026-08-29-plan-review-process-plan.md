# Plan: the plan-review process — an agent-neutral, evidence-grounded review loop

**Date:** 2026-08-29 (revised 2026-09-05 with learnings from the round 2–5 review series on PR #81; revised 2026-09-12 with the same-class signal, the close-the-class fold rule, and the scope freeze, from the corpbook PR #185 and #187 code-review series)
**Status:** In Progress
**Scope:** Define the first repo-owned development workflow: iterative adversarial review of an implementation plan, executable by a capable agent or a human from one plain-prose process definition, producing an append-only sequence of immutable review-round files. Land the process, round schema, verifier, and contribution convention first. The GIWRI-native review slice additionally depends on `agent-plans/2026-08-30-content-index-and-file-publish-plan.md` (bare-hex `ContentRef` lookup and file-or-tree safe Publish), which is its own plan. After the accepted `giwri_schema = "0.3.0"` boundary work makes `project.capture` available to ordinary graph execution, ship the first GIWRI-native one-round review Ritual with the GIWRI project's captured files bound as immutable inputs and the reviewing agent realized through a selected Runtime. Keep the process independent of any one model or orchestration mechanism so later Vigils, bounded recurrence, Publish, and typed Ritual arguments can compose around it without changing what a review round means. The 2026-09-05 revision adds three learnings from running the process by hand over four plans for four consecutive rounds: a **response-options** requirement for whoever addresses findings between rounds, a **convergence assessment** step with named signals, and an optional **spike branch** that a future Vigil approves when a finding can only be settled by measurement. Where the round schema, verifier, or Vigil surface cannot yet carry a learning, it is recorded here as prose and forward-referenced comment rather than invented syntax.
**Consumes:** the repository planning rules in `CLAUDE.md` / future `AGENTS.md`; `docs/authored-surface-schema.md`; `docs/boundary-summon-semantics.md`; `docs/storage-and-execution-view-semantics.md`; `docs/record-registry-semantics.md`; `docs/storage-validation-and-verification.md`; `docs/persistence-schema-freeze-requirements.md`; `docs/control-execution-semantics.md`; the M2.1/M2.2 Runtime, secret-delivery, Waking, harvested-slot, and provenance surfaces; `scripts/architecture-check.test.sh` as the precedent for shell-tested repository scripts; the payload-identity review sequence as design evidence for the process.
**Unblocks:** a checkable contribution requirement that plans carry evidence-grounded converged review; implementation and code-review workflows that can reuse the same review conventions; GIWRI self-hosting/dogfood in which an agent is a swappable payload rather than the orchestrator; later parameterized and recurrent review workflows once typed Ritual arguments, bounded recurrence, and Vigils exist.
**Does not implement:** typed Ritual arguments; multi-round loop control inside a Ritual; Vigils/manual gates (including the spike-approval Vigil of §2 — the operator is that Vigil until M8); authored cyclic/revenant Summon slot-reference syntax; the implementation or code-review workflows; new destructive Publish modes such as merge/force; model-quality scoring; GitHub project-management scaffolding; a new GIWRI semantic record family for review rounds; any Rust/engine change (the storage prerequisite lives in its own plan). The content-index and file-or-tree Publish prerequisite is not implemented here; it is consumed from its own plan. The GIWRI-native Ritual slice is explicitly sequenced after the already-planned `0.3.0` `project.capture` support rather than inventing a temporary clone/token architecture for `0.2.3`. Cyclic/revenant slot syntax is an M8 recurrence-surface design question; this plan freezes only the semantic requirement that later visits receive exact immutable predecessor values rather than ambient "latest" state.

## 1. Why

The useful part of the recent payload-identity review was not that a particular model examined the plan. It was that every finding that survived was grounded in evidence another person could inspect: a source line, a normative document, a schema constant, a test result, or a reproducible mechanism observation. Findings that could not be grounded remained questions rather than quietly becoming architecture.

That process should be explicit, repeatable, and inspectable.

Two rules hold throughout:

> **The process must be executable by a human with no agent at all.** If a person can follow `PROCESS.md`, produce valid round records, and pass the verifier, the workflow measures the review work rather than the review tool.

> **Review records are evidence-grounded and mechanically validated where possible; they are not model-quality attestations.** The verifier can prove structural integrity, content linkage, and that cited material says what the record claims it quotes. It cannot prove that a finding is important, that a reviewer exercised good judgment, or that a remote model name asserted by a payload is cryptographically authentic.

The final judgment therefore remains with the maintainer, but it is made over an inspectable review history rather than an opaque "an agent approved this" claim.

---

## 2. The process (`workflows/plan-review/PROCESS.md`)

`PROCESS.md` is agent-neutral prose written for a capable reader.

### Inputs

One review round receives:

1. one plan under `agent-plans/`;
2. one exact repository/project snapshot containing that plan and the evidence it may cite;
3. all earlier immutable round records for this review line, if any;
4. the repository's authoritative document index/instructions.

For the first shell/manual implementation, an exact review snapshot may be a full Git commit SHA. For the later GIWRI-native Ritual, the authoritative reviewed bytes are the GraphInstance's immutable `project.capture` input. A Git revision may be retained as secondary VCS provenance only when correspondence to that captured state has actually been established; Git is not the semantic source of the Waking's input bytes.

### One round

1. Read the plan in full.
2. Read the authoritative documents its `Consumes` line names and the relevant `CLAUDE.md` / `AGENTS.md` index entries. The plan is not authoritative over `docs/`; where they disagree, the document wins unless the plan explicitly proposes a correction to that document.
3. Verify material factual claims about the repository against the exact review snapshot. Do not accept a claim because it is plausible.
4. Reconstruct the outstanding finding state from all prior rounds. Do not inspect only the immediately previous round: a reopened finding remains open until a later round explicitly closes it.
5. Re-examine every outstanding finding against the revised plan before producing new findings.
6. Produce new findings. A finding is one concrete defect: factual error, contradiction with normative architecture, missing case, unstated assumption, invariant break, scope leak, missing test, impossible checklist item, or similar issue. Each finding must carry inspectable evidence. A concern without adequate evidence is a `question`, not a finding.
7. For each new finding, give a reviewer recommendation: `fix`, `reject`, or `defer`, with reasoning. This is a recommendation, not proof that the maintainer has accepted that disposition.
8. Record lifecycle transitions for previously open findings: `resolved`, `reopened`, `rejected`, or `deferred`, with evidence/reasoning and the actor/source of the decision where relevant. A reviewer may confirm a fix as `resolved` or reopen it; a maintainer decision to reject/defer a finding is represented separately from the reviewer's original recommendation.
9. State the round verdict:
   - `findings` if any finding remains open or a new/reopened finding exists;
   - `converged` only when no finding remains open and the reviewer found no new defect in the reviewed snapshot.
10. Check the plan's layout against the separation rule below: strip the `## Review history` section and read what remains as a guided execution plan. Any review residue outside that section — a finding id, a round number, a probe or record name, a "superseded" narrative, a checklist note that points at the history — is a finding like any other, because it is what the eventual Ritual's mechanical strip will leave behind.
11. Append the convergence assessment described below. It is a reading of the whole review line, not a verdict about this round, and it is what tells the maintainer whether another round is the right next step at all.

### Between rounds: addressing findings with options, a recommendation, and its reason

The round steps above describe the reviewer. The work that happens *between* rounds — the plan author (human or agent) folding the findings back into the plan — is where the round 2–5 series showed the process was weakest, so it gets an explicit requirement here rather than being left implicit.

For every finding that is open or reopened at the start of a fold, the responder must, **before editing the plan**:

1. **Verify the finding's premise against the exact snapshot.** Reviewers are wrong too. In the round 2–5 series a reviewer cited test-only code as production and the fold nearly accepted it; the correction was made only because the premise was re-checked. A finding whose premise fails is answered with a `rejected` transition citing the contrary evidence, not with an edit.
2. **Enumerate the options**, including at minimum: the reviewer's proposal; at least one materially different way of resolving the defect; and explicit `reject` or `defer` where either is defensible. One option is not a choice.
3. **Recommend one option and state the reason it is the best fit**, grounded in the things this repository actually decides by — the GIWRI domain model (immutable causal fact graph, identity-preserving union, derived projections), the architecture the plan sits inside and the authoritative documents that govern it, the intended use of the surface being changed, and the engineering philosophy in `CLAUDE.md` / `docs/engineering-rules.md` (one canonical implementation, tests before replacement, measured rather than assumed, decentralized/parallel operation favoured). "It is the smallest edit" is a reason only when smallness is what the situation calls for.
4. **State the class of inputs the finding belongs to, and apply the option to every member of that class in this fold**, not to the cited instance alone. A finding that names one spelling of a construct (one AST shape that reads a value, one rendering of a character, one await point on a lifecycle) is evidence about the class, and a fold that closes the instance leaves the reviewer to name the next member in the next round. Enumerate the class as a table in the plan with one test row per member. Then **check the chosen option against the neighbouring plans and the other open findings** before applying it. A fold that resolves one finding by moving a definition can double-home it in a sibling plan or contradict a fold two findings later; in round 4 one envelope fix would have double-recorded a field the next finding then had to unwind.
5. **Apply it, then record the transition** with the evidence the reviewer will need to confirm it.

The reason for the requirement is empirical: of the six blocking findings in round 5 across three plans, five were second-order defects introduced by the previous round's fixes. Fixes chosen as "the first thing that closes the finding" are how a review series grows instead of converging. Prompting for options with a recommended, reasoned choice is the cheapest known counter to that, and it produces exactly the record a later reviewer or a Vigil needs to see why the plan reads the way it does.

<!-- Recording. The current `plan-review-round/1` schema has no place for the responder's options and reasoning: `transitions` carry `state` and `evidence` only. Options for where it eventually lives:
  (a) a `response` object on each closing/reopening transition — `{ "options": [..], "chosen": "<index or label>", "reason": "..." }` — in a later record revision; the verifier checks presence and non-emptiness for `resolved`/`rejected`/`deferred`, nothing about quality;
  (b) a separate immutable fold record between rounds, hashed and linked like a round file;
  (c) prose in the plan's own revision note, unverified.
  Recommendation: (a). It keeps one immutable artifact family, makes the responder's reasoning part of the finding's lifecycle rather than a side channel, and the verifier's structural checks extend without a second file format — consistent with §3's "one artifact, hashed as stored bytes" rule. (b) adds a second linked-file family for little gain; (c) is what we have today and is exactly what did not work. Deferred to a schema revision, not done in R0: freezing the response shape before the process has been run with the requirement in prose would repeat the mistake the requirement exists to prevent. Until then the fold reasoning is recorded in the plan's revision note and the PR body, as the round 2–5 series did. -->

### Plan layout: the review history is one strippable section

A reviewed plan has two audiences with different lifetimes. The executor — the agent that eventually runs it, and the Ritual that will run it after that — needs a guided execution plan: design as settled conclusions with the measurements that justify them, non-goals, and a checklist. The maintainer and the next reviewer need the process record: which finding produced which sentence, what was tried and superseded, where the probes and round records live. The second audience's material must not be interleaved with the first's, because the Ritual strips it mechanically and cannot repair prose that leans on it.

The rule, checked at round step 10 and enforced by the verifier:

- The plan's last top-level section is `## Review history`. Everything a reviewer or fold needs to say about *how the plan got here* lives there: round entries, folds, finding transitions, a provenance map from finding to design sentence, the narrative of superseded routes, the location of probes, spike reports, and pre-fold snapshots.
- Above that section the plan reads as a normal guided execution plan. Design paragraphs state the rule and the measurement that justifies it ("a 3-line limit leaves 4 of 60 uncoverable; with no limit, 0 of 60"), not the round that found it. No finding id, round number, probe label, record path, or "see Review history" appears there.
- Checklist items are reference-free: a ticked item may carry a short completion note (date, the number it produced, the section that now holds the outcome), never a finding id or a pointer into the history. A deferred item carries `_(deferred)_` and a `DEFERRED.md` entry, as `CLAUDE.md` already requires.
- A spike that is part of the plan (authorized, run, its results folded) is design, not history: its outcome table stays above the cut; the story of why it was needed and what it overturned goes below.

The separation was arrived at the hard way: the duplication-triage plan's fourth fold left its design sections carrying two thousand words of `rN-fM` archaeology and six sentences that still stated a rule three rounds had replaced, and neither was visible until the history was read out of it. A plan that reads correctly only with its history attached is not converged.

### Convergence assessment

Convergence is a property of the review line, and the round 2–5 series showed that "the blocking count went down" is not enough to claim it is approaching. The assessment appended at step 10 names the signals so the maintainer's decision is made over the same evidence each time:

| signal | how to read it | round 2–5 observation |
| --- | --- | --- |
| **Blocking findings per round** | Should fall monotonically. A plateau or rise after round 2 is the strongest non-convergence signal. | Fell 9 → 6 across the three older plans, but not monotonically per plan. |
| **New findings per round, all severities** | Should fall towards zero. A steady rate means the plan keeps presenting new surface faster than it is being pinned down. | Round 5 still produced 26 findings across four plans. |
| **Second-order share** | Fraction of new findings whose evidence cites text introduced by the previous fold. Above roughly half, the folds themselves are the defect source and the response-options requirement is not being met. | 5 of 6 round-5 blockers were second-order. |
| **Checklist item count per round** | Should stabilize. Monotonic growth round over round is a plan that is being *designed* under review rather than *reviewed*, and is the signal to split it. | Capture plan reached 92 items and the ceilings plan 88, both growing every round; the CI (29) and grammar (21) plans stabilized in one round each. |
| **Premise failures** | Findings whose premise the fold disproved. A rising count means the reviewer is not reading the snapshot; a count of zero for several rounds means it is. | Round 5: every premise checked held. |
| **Findings per decision** | Count of findings, across rounds, whose evidence anchors on one design decision. Three or more against one decision is the signal that the decision, not its implementation, is under review — see "harden a decision it should have questioned" above. | Ceilings plan R5 unsandboxed path: findings in rounds 3, 4, and 5, each enlarging the design; resolved by deleting it. |
| **Same-class findings across rounds** | New findings whose evidence names another member of a class a prior finding already named. Two consecutive rounds is the signal that folds are closing instances, not the class. Second-order share does not catch it (the fold did not introduce the text) and findings per decision does not either (the decision is sound; its coverage is incomplete). | corpbook PR #187 (three lint rules): rounds 1, 3 and 4 each named one more spelling of the same two classes (aliased, destructured, then optional-chained role reads; escaped, entity, then unterminated-entity and raw-sink dashes). corpbook PR #185: rounds 1 and 3 to 7 each named one more await point on one modal lifecycle. |
| **Mechanism added per fold** | Count the mechanisms a fold adds to make a PRIOR fold safe — a guard, a re-route, an exemption, a marker, an accepted residual. Two consecutive folds that add rather than remove say the design is accreting machinery to defend a shape, and the next round will review the machinery. This is not `findings per decision`: no single decision need be accreting for the design as a whole to be. | corpbook's identity plan added a ban-arm re-route, an MFA-block re-route, a replacement route guard and two accepted residuals across two folds, each one making the previous fold safe. A single maintainer decision — answer the simplest fail-closed way — then deleted all five and closed two of three blocking findings, net −23 lines. |
| **Unmeasured premises carried forward** | Findings or questions that keep reopening because they turn on something nobody has measured. Any non-zero count is the spike-branch trigger below. | The ceilings plan carried AppArmor-transition and Landlock-compatibility premises through three rounds until the R0 spike was dispatched. |

From these signals the assessment recommends one of: **another round** (signals falling, second-order share low); **question the decision** (a decision is accreting findings; the next round's brief names it and asks for the simpler rule or for deletion, not for another patch); **close the class by construction** (same-class findings for two rounds; the next fold closes the whole class, and it prefers a construction in which the wrong state cannot be represented over a check that catches it — see "Closing a class by construction" below. Where only a check is possible, the fold enumerates the class as a table with one test row per member, each row able to fail, and the next round reviews the enumeration for completeness rather than probing for the next member); **split the plan** (item count growing; each slice then gets its own review line and the parent keeps only the design decisions the slices consume — the round 2–5 recommendation was slices of roughly thirty items); **spike first** (an unmeasured premise blocks the fold); **verify** (a finding turns on a claim about the tree that the plan text cannot settle — the next round is a verification round, below); **simplify** (mechanism added per fold for two folds; the next round's brief asks the maintainer for the simplest answer that fails closed, and names what that answer would delete, rather than asking for another guard); **freeze and execute** (converged, or the remaining findings are `minor` and the plan is small enough that execution is the cheaper reviewer); or **stop / Vigil** (budget exhausted or disagreement the loop cannot resolve). The recommendation is the responder's; the maintainer decides.

The scope of a review line is fixed at round 1. A component that joins the reviewed plan after round 1 starts its own review line with its own round 1. The trend signals above read a line as one object, and a component added mid-line puts first-review findings into a round the table reads as non-convergence. corpbook PR #187 added a third component after its first round, and its rounds 2 and 3 carried that component's first-review findings.

<!-- Recording and mechanization. Blocking-per-round, new-findings-per-round, and premise-failure counts (`rejected` transitions whose evidence contradicts the finding's evidence) are derivable from the round files the verifier already parses; a `--assess` mode that prints the trend table is cheap and belongs in R0 or R1 once the verifier exists. Second-order share needs attribution the schema does not carry: a finding would have to say which prior fold introduced the text it cites — e.g. `"introduced_by": "<previous_round_hash>"` on the finding, or a diff of `review_content_hash` inputs between rounds. Checklist item count is a property of the plan at each reviewed snapshot, derivable by the same normalization the verifier already applies for `review_content_hash`. Recommendation: add the derivable counts to the verifier as reporting only (never as a gate — a rising count is a signal to a human, not a failure), and defer second-order attribution to a later record revision alongside the `response` object above. The 10-round automated ceiling remains the hard budget; the assessment is what should make it rarely relevant. -->

### Closing a class by construction

**A fold closes a class by making the wrong state unrepresentable, and falls back to a check only where it cannot.** A check is a second artifact that has to keep agreeing with the thing it checks; a construction is the thing itself.

The difference is not theoretical. corpbook held both forms of the same property at once. A lint rule reported a call that could reach a cookie write without answering its fault, and a module boundary made the raw call unexported so no call site could receive a fault as a denial at all — the compiler decided it. When the module boundary landed, the lint rule stopped matching anything and **kept passing**: its own fixtures carried no import, so its suite stayed green and `lint` reported zero errors, and nothing said the guardrail was inert. The construction could not fail that way, because there was no second artifact to fall out of step.

So the fold prefers, in order: a shape in which the wrong state cannot be written (a private binding, a discriminated union with no unchecked arm, a required argument whose type is a literal the author must state); a shape in which writing it fails to compile; and only then a check that reports it. Where the fold lands on a check, the plan says why the construction was not available, because that sentence is what a later round reads to know the class is closed as tightly as it can be.

**A check that can silently stop checking carries its own test that it still matches.** The lint rule above needed one fixture that violates it for real — not a synthetic shape, but the actual import the rule anchors on — because a rule whose baseline is zero reports zero whether it works or not.

### Verification round: settling a claim about the tree

A plan describes code. The review reads the plan, so a finding whose premise is a claim about behaviour **three files away from anything the plan contains** cannot be settled by reading either of them.

This is a different failure from the `premise failures` signal above. There the reviewer has not read the snapshot. Here the reviewer has read it correctly and reasoned about a tree it was never shown. corpbook's fault-triage plan drew a `critical` finding asserting a live authorization bypass; the control flow three files away answered 500, so the request failed closed and the finding was wrong — carefully argued, specific, and wrong.

The process therefore admits a **verification round**: a round whose brief is a list of claims rather than an invitation to find things. It names each claim, says which are load-bearing, and requires the response to state **how** each was checked — the file and line, the command, the probe. It is told what prior rounds settled, so it does not re-derive them.

Its output is not a finding set but a verdict per claim: held, did not hold, could not determine. A claim that did not hold reopens every finding that rested on it, and a claim nobody could determine becomes a spike.

<!-- Schema consequence, not settled here. A verification round's output does not fit `verdict = findings | converged`: its result is a judgement per claim (held / did not hold / could not determine), and its claims are inputs the brief supplies rather than findings it discovered. Two candidate shapes: a third `verdict` value with the per-claim results carried in a `claims` array, or a distinct round kind with its own body, which keeps `verdict` meaning what it means today. The second is likelier correct, because a verification round does not decide whether the plan converges — it decides whether the evidence a prior round rested on is real. Either way a claim that did not hold must be able to reopen a finding by id, which the existing `transition = reopened` already expresses, so the finding-state reconstruction in §5 needs no new rule. Defer to a later record revision alongside the `response` object. -->

Verification rounds are cheap relative to what they prevent, and in corpbook's identity line the verification round was the one that paid: it built the auth library's own session endpoint against an in-memory adapter to establish what a cookie-less call actually returns, ran probe fixtures against the lint rule to establish that it still matched, and from that found a privilege bypass that three rounds of reading had not.

### Spike branch: settling a premise by measurement

Some findings cannot be resolved by reading. A claim about how a kernel mechanism composes, what a runner's fetch actually does, or whether a profile transition preserves isolation is true or false in the machine and no amount of re-review moves it. The round 2–5 series carried several such premises through three rounds before a bounded spike (`agent-plans/2026-09-03-waking-resource-ceiling-plan.md` §3 R0) was authorized to measure them; the CI plan's fetch-sequence measurements resolved its equivalent findings in one round precisely because they were measured before the fold.

The process therefore admits a **spike branch**: when a finding or the convergence assessment identifies an unmeasured premise, the responder proposes a spike as a bounded checklist slice — the questions it must answer, the mechanism it will exercise, the form its evidence takes (today `command` evidence with retained output; later Waking evidence), what it must *not* do (no production code path change, no plan execution beyond the slice), and the plan items whose wording depends on the answer. The spike runs on its own branch or worktree, produces its measured table, and the **next review round consumes that table as evidence**: findings that turned on the premise are closed or reopened against the measurement, and the plan items it named are rewritten from it before the round begins.

Approval of a spike is a maintainer decision, distinct from authorizing the plan: a spike is authorized work, and this repository's planning rule is that plans are proposals until explicitly authorized. In the recurrent form this is the natural first use of a Vigil that is *optional* rather than budget-triggered: the loop pauses, presents the spike proposal and the assessment that motivated it, and resumes with the spike's output bound as an ordinary immutable input to the revenant review — or continues without a spike if the Vigil declines.

```text
review(Pn) -> assessment: unmeasured premise
          -> Vigil (today: the operator): approve spike?
                yes -> spike slice on branch -> measured evidence (immutable)
                       -> fold items named by the spike -> immutable P(n+1)
                       -> revenant review(P(n+1), evidence)
                no  -> fold without it, finding stays open or is deferred with reason
```

<!-- Vigils do not exist; the operator is the Vigil until M8, and this subsection records the shape so M8's Vigil design has a concrete optional-branch use case alongside the budget-exhausted mandatory one. Nothing here changes round semantics: a spike's output is evidence, the round that consumes it is an ordinary round, and the spike proposal itself is best recorded as a `question` with a proposed resolution until a schema revision gives it a place (candidate: `"resolution": "spike"` plus a pointer to the spike slice in the plan). The authored form — a Summon that runs the spike as a Waking whose harvested output is bound into the next review visit — is exactly the revenant-input problem M8 owns; do not invent syntax for it here. -->

### Convergence and automated budget

Convergence, not round count, is the success criterion. A review converges when the outstanding finding set is empty and a fresh pass finds nothing new.

**One clean pass stops the line.** A reviewer is not deterministic: corpbook ran the same reviewer twice over one unchanged commit and got no findings in the first pass and three blocking findings in the second. So a single clean pass is weaker evidence than it looks, and the honest reading is that it does not prove the plan is finished.

**It is still the stopping point, and the reason is that further rounds are not free.** A reviewer with nothing left to find does not return nothing; it returns something — and what it returns is increasingly a hallucinated premise or a design elaboration nobody needs, which the next fold then builds machinery to satisfy. That is the `mechanism added per fold` signal arriving from the other direction. A line that reaches a clean pass has, by construction of the rounds before it, already answered its blocking findings; the marginal round after that buys a `minor` and risks a `critical` that is not true.

So the rule is: **the first clean pass ends the line.** Where the maintainer wants more assurance than one pass gives, the answer is a verification round against the claims that matter, not another open-ended round — a bounded question set converges where an invitation to find things does not.

Automated recurrence must nevertheless have a hard operational budget. The **tentative initial automated ceiling is 10 review rounds before a Vigil/operator handoff**. Ten is not a semantic failure threshold: it is an empirical safety/control default. A plan that has not converged after ten automated passes is likely to contain a deeper architectural problem, an unresolved disagreement, or a defect the automated loop cannot repair productively. The exact default may be adjusted later from observed review histories.

Reaching the automated ceiling therefore means:

```text
not converged after 10 automated rounds
    -> stop autonomous recurrence
    -> Vigil / human review
    -> operator may revise architecture, grant another bounded budget,
       defer/reject the plan, or stop
```

It never means "round 10 implies approval" or "round 10 mechanically rejects the plan."

A future typed Ritual argument such as `max_review_rounds`, defaulting initially to `10`, is the natural invocation-level control once Ritual arguments exist.

### Future recurrence is ordinary immutable dataflow

The eventual automated loop does not need mutable review-history state. GIWRI already defines revenance as a new Activation that resolves its inputs anew from its new causal position, while ordinary downstream dependencies consume immutable Activation-resolution values. The intended review loop therefore passes finalized round artifacts forward as ordinary immutable inputs.

Conceptually:

```text
review Activation R1
    -> candidate1
    -> finalize round1
    -> immutable round1 file
              |
              v
revise / next causal step
              |
              v
review Activation R2
    inputs: current project state + round1
    -> candidate2
    -> finalize round2
    -> immutable round2 file
              |
              v
...
```

The `current project state` input is always an **explicit immutable value**. Admission `project.capture` is produced exactly once at GraphInstance admission and never refreshes merely because control recurs. An automated revision/fix Activation produces a new immutable project tree/value, and the revenant review consumes that exact output. If recurrence stops at a Vigil and a human/operator edits the mutable host project, recurrence resumes only after an explicit Capture observes that revised host state and produces the next immutable project tree/value. No revenant review discovers mutable host state ambiently and no later visit silently reuses the name `project.capture` to mean "whatever the project looks like now."

Conceptually:

```text
automated path
    review(P1) -> revise -> immutable P2 -> revenant review(P2)

Vigil/human path
    review(P1) -> Vigil -> human edits mutable host project
                       -> explicit Capture -> immutable P2
                       -> revenant review(P2)
```

A later round receives the **whole `.review/` directory** of finalized rounds as one immutable tree input, not merely the immediately prior file: §2 step 4 requires the reviewer to reconstruct finding state from *all* prior rounds, and a payload handed only the last file would have hash links it has no way to resolve. The directory is small and immutable, so this costs nothing and settles the question now. The exact authored recurrence shape waits for the bounded-recurrence/Vigil surface. The important architectural point is already settled: **review history and revised project state flow forward by explicit immutable value reference; each revenant review Activation resolves the exact prior artifacts/state it is declared to consume.** Artifact causality remains acyclic even though control revisits the review Summon.

The exact authored syntax by which a cyclic/revenant Summon refers to output slots or values produced on prior visits is **not** specified here. That belongs to M8, together with bounded recurrence and Vigils. M8 must define a syntax/typing model that makes the causal predecessor explicit and preserves the existing prohibition on ambient producer-name/path/"latest" discovery. This plan requires the semantic behavior above but intentionally does not invent cyclic slot syntax ahead of the recurrence architecture.

The current file representation is intentionally compatible with that future. No separate architectural subsystem is required merely to carry round files from one review Activation to the next. The exact placement of automated finalization between review visits is implementation work over the planned recurrence/provenance surfaces, not a prerequisite for the current one-round workflow.

### What a reviewer must not do

- rewrite the plan instead of reviewing it;
- approve on style;
- turn unsupported speculation into a finding;
- raise findings about an explicit non-goal unless the non-goal itself creates a defect;
- cite evidence it has not read;
- claim remote model/authentication provenance more strongly than recorded execution evidence supports;
- **harden a decision it should have questioned.** A finding of the form "your mechanism for X has gap Y" is only sound if X should exist. Before raising the third finding against one decision, the reviewer asks whether the decision is the defect: what purpose the surface serves, whether the repository already answers the same question elsewhere by a simpler rule, and whether the accumulated mechanism is proportionate to what it protects. The round 2–5 series produced the worked counter-example: three rounds of findings against the unsandboxed-path enforcement design in the ceilings plan each fixed a real gap — a second helper's packaging cost, then a refusal that killed the path's purpose, then an AppArmor transition that made "no isolation" false — and each round made the design larger, until the owner asked why a development path that already records its own weakness was being made to enforce anything at all. The repository's existing answer (record truthfully under a kind that names the envelope) was in a document the plan cited. Review had been making the plan worse. A reviewer who sees a decision accreting findings round over round raises **one** finding — "this surface should not exist; here is the simpler rule the repository already uses" — with the accretion itself as evidence, in place of a fourth patch.

---

## 3. Physical review history: immutable round files

The physical repository representation is **not** one growing JSON array. Each round is one immutable UTF-8 JSON file:

```text
agent-plans/2026-08-29-example-plan.review/
    0001-<sha256>.json
    0002-<sha256>.json
    0003-<sha256>.json
```

The directory is the repository convention for one logical review history. A new round never rewrites an earlier round.

This shape is intentional:

- safe/create-only Publish can eventually publish a new round file without requiring merge/force mutation;
- individual rounds have stable raw-file fingerprints that can be cited directly;
- later review Activations can consume finalized prior-round files through ordinary immutable graph dataflow;
- two independently produced candidate rounds can exist without pretending filesystem append order reconciles them;
- review-history branching/reconciliation can be designed later without abandoning the record format.

### 3.1 Round hash: hash the file, do not invent another canonical value

A finalized round contains **no self-hash field**. The add-round operation first constructs the complete round body, including trusted provenance it is responsible for attaching, then serializes the round exactly once as UTF-8 JSON and writes one final byte sequence. It computes SHA-256 over those **exact file bytes** and places the full hash in the filename:

```text
0007-a4f3...<64 hex>....json
```

The next round carries:

```json
"previous_round_hash": "sha256:<full hash of exact prior file bytes>"
```

Round 1 carries `previous_round_hash: null`.

The verifier checks a round's own identity by hashing the bytes it actually read and comparing them with the filename. It checks history linkage by comparing `previous_round_hash` with the exact prior file's raw-byte hash.

This is deliberately **not** a new GIWRI canonical semantic-value encoding and does not use a second JCS implementation. `jq` may be used by add-round to emit a stable repository formatting convention for readability/diff stability, but verification of round identity never reserializes the JSON: it hashes the stored bytes.

The SHA-256 filename/link is therefore a review-tool integrity fingerprint, not a `giwri_core::ContentDigest` and not a new digest domain. When GIWRI later harvests one of these round files, the file independently receives GIWRI's ordinary raw-byte `file-content` BLAKE3 identity under the existing storage law. The two identities answer different questions and neither replaces the other.

Conceptually:

```text
completed round body
    -> serialize once
    -> exact UTF-8 file bytes B1
    -> SHA256(B1) = H1
    -> 0001-H1.json

completed round body 2
    previous_round_hash = H1
    -> exact file bytes B2
    -> SHA256(B2) = H2
    -> 0002-H2.json
```

No field-exclusion rule, self-referential digest, JCS subset, float restriction, or Unicode-key restriction is needed.

### 3.2 Candidate body versus finalized round

A reviewer — human or payload — produces a **candidate body**, not the final repository file.

The candidate owns review content:

- verdict;
- findings/questions;
- finding transitions/recommendations;
- reported reviewer/model metadata;
- evidence citations.

Trusted host/operator-side add-round tooling owns facts the reviewer cannot truthfully manufacture:

- next round number;
- `previous_round_hash`;
- `reviewer.waking`, when supplied by machine-readable GIWRI execution evidence;
- `reviewed_snapshot.project_capture`, when supplied by machine-readable GIWRI execution evidence;
- `reviewed_snapshot.git_revision`, only when correspondence to the reviewed snapshot is established rather than guessed from the current worktree;
- the final serialization and raw-file SHA-256 filename.

`plan.content_hash` and `plan.review_content_hash` are re-derived by add-round/verifier rather than trusted from reviewer output.

For a Waking-produced review, attaching a real Waking ID to arbitrary bytes is not sufficient provenance. Before add-round records `reviewer.waking`, machine-readable GIWRI evidence must establish that the candidate being finalized is **the exact immutable value harvested from the review Activation's declared round output slot**. The candidate's ordinary GIWRI file-content identity/output reference and the recorded Waking/Activation relationship are therefore the bridge from payload output to finalized repository round.

The recorded half of that bridge **already exists**. The `WakingResult` record carries `harvested: Vec<HarvestedValue>` (`crates/giwri-exec/src/exec_records.rs`), and `why waking` renders every declared slot as `WhySlot { slot, value: WhyValue { kind, content } }` (`crates/giwri-cli/src/why_execution_command.rs`), where `content` is the harvested value's canonical content identity. What is missing today is not another provenance record; it is a general host-side way to retrieve the exact immutable file named by that identity without reimplementing GIWRI's hashing in shell. `agent-plans/2026-08-30-content-index-and-file-publish-plan.md` supplies that operation by generalizing safe Publish to file-or-tree `ContentRef`s. Finalization then asks `why waking` for the `round` slot identity and Publishes **that recorded immutable file** into a fresh temporary destination before parsing/finalizing it. There is no arbitrary candidate-path comparison step and no local reimplementation of the GIWRI content digest.

`plan-review-add-round.sh` is **trusted operator-side repository tooling**, not an engine operation. If equivalent behavior later moves behind GIWRI Capture/Publish machinery, that is a separate implementation placement; this plan does not call an ordinary host script "engine-side" merely because it consumes engine evidence.

#### 3.2.1 Content lookup and file-or-tree Publish: consumed, not designed here

The storage seam this finalization depends on — a rebuildable content index in the existing `redb` file resolving a bare 64-hex `ContentRef` to a versioned representation descriptor carrying the self-describing canonical `ContentDigest`, and `giwri publish <content-ref>` for one immutable file or tree — is designed and sequenced in `agent-plans/2026-08-30-content-index-and-file-publish-plan.md`. That plan owns its documentation reconciliation, its Rust gate, and its relationship to `FUTURE_SCALING_CONCERNS.md`. This plan consumes exactly one capability from it: retrieving the exact immutable file named by a recorded content identity through safe Publish into a fresh temporary path, so finalization never reimplements GIWRI's hashing in shell.

### 3.3 Reviewed snapshot and Git correspondence

The reviewed snapshot has two possible evidence strengths.

#### Git-addressable shell/manual round

```json
"reviewed_snapshot": {
  "project_capture": null,
  "git_revision": "<full 40-hex commit sha>"
}
```

The full commit names the exact repository snapshot against which source/doc citations are checked.

#### GIWRI-native round

```json
"reviewed_snapshot": {
  "project_capture": "<immutable captured tree/value identity>",
  "git_revision": null
}
```

For a GIWRI-native round, `project_capture` is authoritative for what bytes the Waking reviewed.

A later `git_revision` may be attached only when a trusted mechanism proves that Git revision corresponds to the captured project state under the applicable project Capture envelope. **`HEAD` plus a clean worktree after the review is not proof**: HEAD can move between admission Capture and add-round while the worktree remains clean. Add-round must never attach the current `HEAD` merely because `git status` is empty.

The correspondence mechanism is **re-capture of a pristine checkout**, and it needs no new adapter and no second encoder. To prove that commit `X` corresponds to a Waking's `project.capture`: check `X` out into a fresh, clean worktree (`git worktree add --detach`), run `giwri capture --json` there under the same project `[capture]` envelope, and compare the printed `tree:` digest with the round's `project_capture`. Equal digests are proof by construction — same captured state, same canonical encoder, same identity — and `giwri capture` is already deterministic for equal state (`crates/giwri-cli/src/capture_command.rs`, `two_captures_of_the_same_state_agree_on_the_tree`). Unequal digests establish non-correspondence; add-round then attaches no `git_revision`. The check is performed when the invocation *proposes* a commit, never by inferring one. It also gives add-round the captured bytes it needs to re-derive `plan.content_hash` and `plan.review_content_hash` for a Capture-backed round.

Until R2's admission-Capture/output-provenance prerequisites are available machine-readably, Capture-backed rounds remain valid local review evidence but cannot make stronger Waking/Git provenance claims than the available records support. A checked-in contribution claim uses Git-addressable rounds, or Capture-backed rounds whose correspondence was proven as above.

This preserves the hierarchy:

```text
project.capture
    = authoritative bytes reviewed by GIWRI

verified git_revision correspondence
    = optional VCS provenance / CI addressability
```

Git never becomes authoritative over a Waking merely because CI can read it more easily.

### 3.4 Plan identity and review freshness

The plan block contains repository-local hashes, not GIWRI semantic digests:

```json
"plan": {
  "path": "agent-plans/2026-08-29-example-plan.md",
  "content_hash": "sha256:...",
  "review_content_hash": "sha256:..."
}
```

`content_hash` is SHA-256 over the exact plan bytes reviewed.

`review_content_hash` addresses a repository-specific problem: implementation plans are required to mutate mechanically during execution (`Status`, `[ ] -> [x]`, and explicit deferred markers). Those bookkeeping changes should not force a new architecture review, while substantive plan changes must.

The review-content normalization therefore ignores **only** explicitly enumerated mechanical execution bookkeeping:

- the value of the top-level `**Status:**` metadata field;
- checklist marker state (`- [ ]` versus `- [x]`);
- the exact `_(deferred)_` marker attached to an existing checklist item.

It does **not** ignore changed prose, new/deleted checklist items, reordered requirements, changed commands, changed scope, changed tests, altered non-goals, or any other semantic content.

The normalized bytes are hashed with SHA-256 as a review-tool freshness fingerprint. This normalization is local workflow tooling, not GIWRI canonical semantic identity and not a replacement for authored-definition normalization.

### 3.5 Trusted process/tooling boundary

The repository under review is review **data**; it must not be able to redefine the automated checker that declares its own review valid in the same untrusted change.

`PROCESS.md`, schemas, wrappers, and build definitions remain checked-in and reviewable, but automated enforcement uses a pinned/trusted process version:

- reviewer Runtime images contain the executable review harness and reviewer adapter version used for the Waking;
- the review Summon invokes that Runtime-provided harness, not an executable script out of `/repo` merely because the reviewed project contains one;
- CI validating a PR uses a verifier version pinned by trusted/base-branch workflow state (or equivalent trusted artifact), not blindly the verifier implementation supplied by the candidate PR. Concretely, on GitHub: the repository's CI currently runs on `pull_request`, which executes the workflow file *from the PR head*, so today a PR can rewrite the job that checks it. The trusted shape is the base-branch workflow (the `pull_request_target` event) with the PR head checked out into a subdirectory **as data only**, the base-branch verifier run over that directory, no PR-supplied script or workflow ever executed, and `permissions: contents: read`. Checking out the PR head and executing anything from it under `pull_request_target` is the well-known privilege escalation and is exactly the §3.5 violation this rule exists to prevent — the reviewed tree is data to CI as it is to the reviewer;
- the trusted `pull_request_target` job uses `persist-credentials: false`; does not initialize PR-controlled submodules; does not fetch Git LFS content unless a separately reviewed requirement makes it necessary; pins third-party Actions to immutable commit SHAs rather than mutable tags; and does not restore PR-controlled executable caches, artifacts, generated tooling, or dependency outputs into the trusted verifier's execution path. If a future optimization introduces any such input, its trust and integrity rule must be explicit before adoption;
- a PR intentionally changing the process/schema/verifier is bootstrapped and reviewed under the previously trusted version, then becomes eligible to be the trusted version for later changes.

Round schema/process metadata must identify the governing review contract strongly enough that an old verifier never silently interprets a new process as if nothing changed. The exact packaging mechanism is implementation detail; the trust boundary is not.

---

## 4. Round record

Illustrative round 1 body, stored in a file whose filename contains the SHA-256 of these exact stored bytes:

```json
{
  "schema": "plan-review-round/1",
  "process": "plan-review/1",
  "round": 1,
  "previous_round_hash": null,
  "reviewed_snapshot": {
    "project_capture": null,
    "git_revision": "0123456789abcdef0123456789abcdef01234567"
  },
  "plan": {
    "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
    "content_hash": "sha256:...",
    "review_content_hash": "sha256:..."
  },
  "reviewer": {
    "kind": "agent",
    "reported_agent": "codex",
    "reported_model": "gpt-5.x-codex",
    "waking": null
  },
  "verdict": "findings",
  "transitions": [],
  "findings": [
    {
      "id": "r1-f1",
      "severity": "blocking",
      "summary": "Example factual defect",
      "evidence": [
        {
          "kind": "source",
          "path": "crates/example/src/lib.rs",
          "line": 48,
          "quote": "exact source text"
        },
        {
          "kind": "doc",
          "path": "docs/example.md",
          "section": "Relevant heading",
          "quote": "exact supporting text"
        }
      ],
      "recommendation": "fix",
      "proposal": "Concrete correction."
    }
  ],
  "questions": []
}
```

Illustrative later round:

```json
{
  "schema": "plan-review-round/1",
  "process": "plan-review/1",
  "round": 2,
  "previous_round_hash": "sha256:<exact raw-byte hash of round 1>",
  "reviewed_snapshot": {
    "project_capture": "tree:b3:...",
    "git_revision": null
  },
  "plan": {
    "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
    "content_hash": "sha256:...",
    "review_content_hash": "sha256:..."
  },
  "reviewer": {
    "kind": "human",
    "reported_agent": null,
    "reported_model": null,
    "waking": null
  },
  "verdict": "converged",
  "transitions": [
    {
      "finding": "r1-f1",
      "state": "resolved",
      "evidence": [
        {
          "kind": "doc",
          "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
          "section": "Corrected section",
          "quote": "exact corrected text"
        }
      ]
    }
  ],
  "findings": [],
  "questions": []
}
```

### 4.1 Closed vocabularies

```text
verdict        = findings | converged
severity       = blocking | should-fix | minor
recommendation = fix | reject | defer
transition     = resolved | reopened | rejected | deferred
evidence.kind  = source | doc | command
reviewer.kind  = human | agent | service | unknown
```

A stable finding id is introduced once and transitions over the whole history. Reopening does not create a new finding id merely because another round observed that the defect still exists.

### 4.2 Evidence classes

`source` evidence contains exact `path`, `line`, and `quote` and can be mechanically checked against an addressable reviewed snapshot.

`doc` evidence contains exact `path`, `section`, and `quote`; the verifier checks both heading existence and quoted supporting text where it has access to the reviewed bytes.

`command` evidence is **reproducibility evidence**, not something CI blindly executes. It records the command, the observation/output claimed, and where applicable a retained artifact/result reference. The verifier validates structure/linkage but does not execute arbitrary commands from PR-controlled JSON.

A future GIWRI-native round can point at retained Waking evidence for a command observation. Until then, command evidence is explicitly weaker than a mechanically checked repository quote.

### 4.3 Reviewer provenance

`reported_agent` and `reported_model` are descriptive/asserted metadata unless stronger provenance exists. A Waking identity proves that GIWRI authorized and observed a particular payload attempt under a pinned Runtime realization; it does not by itself cryptographically prove that a remote model service executed the marketing/model name reported by the payload.

The record therefore does not overload reported model strings as authority identity. GIWRI's existing Runtime/Waking/executor/principal evidence remains the stronger source for facts it actually records.

---

## 5. Finding-state reconstruction

The verifier reconstructs finding state across **all rounds**, not only `n-1`.

State starts when a finding id appears in `findings`:

```text
new finding -> open
```

Legal transitions are:

```text
open      -> resolved | rejected | deferred
resolved  -> reopened
rejected  -> reopened
deferred  -> reopened
reopened  -> resolved | rejected | deferred
```

A finding that is reopened becomes outstanding again under the same id until another legal closing transition appears.

A `converged` round is valid only when:

1. all earlier findings reconstruct to a non-open/non-reopened terminal state;
2. the current round contains no new findings;
3. the current round introduces no `reopened` transition.

The verifier rejects duplicate ids, impossible transitions, transitions against unknown findings, and histories whose final verdict disagrees with reconstructed state.

This keeps the durable review record distinct from one reviewer's recommendation. A finding may recommend `defer`; the history does not treat it as deferred until a corresponding transition records that decision.

---

## 6. Verifier (`scripts/verify-plan-review.sh`)

Shell, dependency-light (`jq`, `git`, SHA-256 tooling), with `scripts/verify-plan-review.test.sh` in the style of `architecture-check.test.sh`.

The repository copy is the implementation/source for the verifier, but a PR must not gain authority to weaken the verifier and then validate itself with that weakened copy. Normal CI review enforcement therefore executes a pinned trusted/base version of the verifier/process contract. Changes to the verifier/process are themselves reviewed under the preceding trusted version before becoming the next trusted version.

The verifier accepts a plan path or review-directory path and checks:

### Structure and raw-file identity

- filenames are exactly `<zero-padded-round>-<64 lowercase hex>.json`;
- hashing each file's exact bytes with SHA-256 reproduces the hash in its filename;
- each file parses as one JSON object matching the declared round schema/process contract;
- round numbers are contiguous for one linear review line;
- each `previous_round_hash` equals the exact prior file's raw-byte hash;
- all closed vocabularies are respected;
- finding ids and lifecycle transitions are legal over the whole history.

The verifier **does not reserialize a round to verify its hash**. Parsing validates structure; hashing validates exact stored bytes. Formatting changes intentionally change the raw-file hash without changing the logical review interpretation.

Because the hash is over exact bytes, line-ending normalization on checkout would break review-file hashes. R0 therefore adds `.gitattributes` rules scoped to the immutable review artifacts themselves, not arbitrary JSON beneath `agent-plans`:

```gitattributes
agent-plans/*.review/*.json -text
workflows/plan-review/acceptance/**/*.json -text
```

The verifier test suite carries a CRLF-mangled fixture that must fail with a diagnostic naming line-ending normalization so the failure is legible rather than a bare hash mismatch.

### Reviewed content

For a Git-addressable review snapshot:

- `git_revision` must be a full commit SHA, not an arbitrary rev expression;
- the plan path exists at that exact revision;
- `plan.content_hash` matches the exact plan bytes there;
- the cited revision is reachable in the checkout — CI must check out with full history (`fetch-depth: 0`) or otherwise obtain the exact SHA;
- `plan.review_content_hash` matches the verifier's narrow bookkeeping-normalization algorithm;
- each `source` citation's path/line/quote resolves at that exact revision;
- each `doc` citation's path contains the named heading and quoted supporting text at that exact revision.

For a GIWRI-native project-Capture review, the pinned Runtime review harness performs equivalent citation validation directly against the materialized immutable `/repo` tree before emitting its candidate. The finalized record retains `project_capture`. The shell/CI verifier must not pretend it can re-check Capture-backed citations from Git unless trusted Capture/Git correspondence has been recorded.

### Plan layout

For the plan at the reviewed snapshot of a converged round (and, under `--require-current-plan`, the current plan). A round that returns findings may review a plan that still carries residue, since residue is one of the defects a review finds, so its snapshot is not layout-checked:

- exactly one `## Review history` H2 exists and it is the last H2 in the file;
- no line above it matches the review-residue lexicon: a finding id (`\br[0-9]+-f[0-9]+\b`), a question id (`\bq[0-9]+\b` in the `qN` sense used by the round records), `[Rr]ounds? [0-9]+` (a singular or plural round reference), `round-[0-9]+`, a `.review/` or scratchpad record path, or the literal `Review history` outside the heading itself;
- no checklist item (`- [ ]` / `- [x]`) anywhere in the file matches that lexicon.

Open question for R0 (raised in the triage plan's round 5): whether the check should also resolve intra-plan `§N` references to existing headings, since a section merge left four dangling `§6` references that only a reader caught. The lexicon is a named constant beside the other verifier constants and is deliberately narrow: it catches what the mechanical strip would leave behind, not every stylistic lapse. A plan failing this check fails verification with the offending line, the same as any structural defect; it is not a warning.

### Convergence, CI-verifiability, and current-plan freshness

These are distinct checks:

- `--require-converged` means only that the reconstructed finding state has converged.
- `--require-ci-verifiable` additionally requires sufficient Git-addressable snapshot evidence for CI to mechanically re-check every source/doc citation that underwrites the review claim. A Capture-only round is structurally valid but does not satisfy this mode until Capture/Git correspondence has been proven.
- `--require-current-plan` computes the current plan's `review_content_hash` and requires it to equal the latest converged round's value. Mechanical status/checklist progress remains legal; substantive changes require another review round.

The contribution gate can require all three without redefining what convergence itself means.

### Security hardening

The scripts operate on PR-controlled JSON, so tests must cover hostile path/revision/string input. Requirements include:

- no `eval`;
- every shell expansion argument-safe and quoted;
- paths constrained to repository-relative plan/source/doc locations and rejected when they escape;
- Git revisions accepted only as full commit SHAs for Git-backed rounds;
- no execution of `command` evidence;
- no command substitution or path interpretation from record strings;
- deterministic diagnostics naming the offending round/id;
- every check below is bounded by the pre-parse resource limits, so a hostile review history cannot exhaust the trusted verifier's time or memory before a single structural check runs.

### Pre-parse resource limits

The trusted `pull_request_target` verifier runs shell+`jq` over a PR-controlled review history with no other sandbox around it, so its own resource consumption is part of the trust boundary, not only its parsing correctness. Before any round file is parsed, the verifier walks the candidate review directory against a fixed, deterministic set of numeric limits and refuses the whole input with a clear diagnostic — naming the limit and the offending file — the moment any bound is exceeded. No round is parsed, and no `jq` invocation touches file content, until the walk completes clean.

The limits (defaults below; each is a named constant at the top of `scripts/verify-plan-review.sh`, tunable without changing the check structure):

- **round-file count** per review directory: 500;
- **per-file size**: 1 MiB;
- **total review-directory size**: 32 MiB;
- **JSON nesting depth** (objects/arrays combined): 32;
- **findings per round**: 200;
- **evidence entries (`source`/`doc`/`command`) per finding**: 50;
- **string field length** (any single JSON string value, including quotes/paths/messages): 8192 bytes.

Enforcement notes:

- file count and per-file/total size are checked with `find`/`stat` before any file is opened for parsing;
- nesting depth is checked by a bounded, non-recursive-descent structural pass (`jq`'s own recursion is not trusted to fail safely on adversarial depth — the pre-check exists precisely so `jq` is never invoked on a file that could make it recurse unbounded) before the schema/semantic passes run;
- findings-per-round and evidence-per-finding counts are read once via a single bounded `jq` query per file and compared against the limit before whole-history reconstruction begins, so reconstruction never iterates an attacker-chosen number of records;
- string length is enforced as part of the same bounded structural pass that checks nesting depth, not as a separate re-scan;
- verification never reparses the same round file more than once per invocation: the structural/limits pass, schema pass, and semantic/citation passes share one parsed representation per file rather than re-invoking `jq` per check, so per-file cost is linear in that file's (already bounded) size and the whole-history cost is linear in the (already bounded) round count.

These are availability limits, not review-semantics limits: a review history that legitimately needs a larger bound is a process/tooling change to the named constants, reviewed like any other verifier change under §3.5's trusted-bootstrap rule, not a runtime override a candidate PR can request for itself.

### What the verifier deliberately cannot prove

It does not decide:

- whether a finding is important;
- whether a maintainer's rejection/defer decision was wise;
- whether a `converged` reviewer missed something;
- whether a reported remote model name is authenticated;
- whether reproducibility evidence would reproduce on every machine;
- that a Git revision corresponds to a `project.capture` merely because both were observed near the same time.

The verifier establishes record integrity and checkable evidence, not review omniscience.

---

## 7. Current/manual add-round operation

Before a GIWRI-native Publish/finalization step exists, adding a round is a repository operation that creates one new immutable file.

`scripts/plan-review-add-round.sh`:

1. validates the reviewer candidate body;
2. reads and verifies the existing review directory;
3. determines the next exact round number;
4. fills/checks `previous_round_hash` from the prior file's exact bytes;
5. for a Waking-backed review, reads the review Waking's declared `round` slot from machine-readable `why waking`, uses generalized safe Publish to materialize **that exact recorded immutable file** into a fresh temporary destination, and only then attaches `reviewer.waking`; for a manual candidate, uses the explicitly supplied candidate file without claiming Waking provenance;
6. attaches other trusted provenance supplied by the invocation (`project_capture` and only a proven `git_revision`);
7. re-derives `plan.content_hash` and `plan.review_content_hash` against the reviewed snapshot available to it;
8. serializes the completed body once to a temporary UTF-8 JSON file using the repository formatting convention — **frozen per `schema` version** (two-space indent, sorted keys, LF, trailing newline, stated beside `round.schema.json`) so future tooling cannot silently change the bytes for an old format;
9. hashes those exact temporary-file bytes with SHA-256;
10. atomically creates `<NNNN>-<hash>.json` and refuses overwrite/collision;
11. re-runs the full verifier.

There is no `round_hash` field to fill and no self-referential encoding problem.

For manual/Git-addressable review, the invocation names the exact Git revision reviewed and add-round verifies citations/hashes against it. For a GIWRI-native review, add-round accepts `project_capture` and Waking/output provenance only from machine-readable GIWRI evidence associated with that review Activation; it does not accept reviewer-authored strings as authoritative provenance.

**R2 prerequisites:** the landed `0.3.0` admission-Capture/inspection path and the content-index plan's file-or-tree Publish must expose enough machine-readable/host-side capability for operator-side finalization to associate all three facts:

1. the review Waking/Activation;
2. that GraphInstance's exact admission `project.capture` identity;
3. the exact immutable file-content/output identity harvested for the review Summon's declared `round` slot, already available through `why waking`'s recorded `WhySlot.value.content`, plus a trusted way to retrieve that exact immutable file by content reference (file-or-tree safe Publish from the content-index plan) — **landed** (2026-09-01): `giwri publish <content-ref> --to <dest>` retrieves it, accepting the bare content id or the canonical digest.

Only fact 2 requires a new execution-provenance exposure from the `0.3.0` boundary work. The slot identity already exists; the content-index plan is the local storage/CLI prerequisite that makes the recorded identity directly retrievable without shell-side digest reimplementation. Git correspondence itself requires no new encoder: §3.3 proves it with the existing `giwri capture --json` path.

This physical shape is already compatible with future safe Publish and recurrence: the orchestration changes, but one logical review round remains one immutable file that can be routed as ordinary input to a later Activation.

---

## 8. GIWRI-native one-round Ritual — after `project.capture`

Do **not** build a temporary `0.2.3` clone-based Ritual.

The review Ritual lives in the GIWRI project and reviews that project's captured files. Once the accepted `0.3.0` boundary work makes `project.capture` available to ordinary command Summons, the review Waking receives the captured project as an ordinary immutable input.

The reviewed project contains `PROCESS.md` and workflow source for humans/development, but automated review execution uses the **pinned Runtime-provided review harness**, not executable code taken from `/repo`.

Conceptually:

```text
GIWRI project mutable files
        |
GraphInstance admission Capture
        |
        v
project.capture
        |
        v
review Summon
    /repo/    <- immutable project data/input
    /out/     <- private create scope
    Runtime   <- pinned review harness + reviewer CLI/userspace
                 + model secret + network
        |
        v
/out/round-candidate.json
        |
        v
harvested immutable candidate C
        |
why waking exposes C's exact immutable content identity
        |
trusted finalization Publishes C from GIWRI storage to a fresh temp file,
then attaches execution/snapshot provenance
        |
        v
NNNN-<raw-file-sha256>.json
```

Illustrative target shape after `0.3.0`:

```toml
giwri_schema = "0.3.0"

[ritual]
name = "plan-review-round"
entries = ["review"]
default-runtime = "codex-reviewer"

[ritual.runtime.codex-reviewer]
source = { oci = "<digest-pinned reviewer image>" }
capabilities = ["network"]
secrets = [{ ref = "model", env = "OPENAI_API_KEY" }]

[ritual.summon.review]
command = ["/usr/local/bin/giwri-plan-review-round", "/repo"]
input = [
  { from = "project.capture", target = "/repo/", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.round = { path = "/out/round-candidate.json", kind = "file" }
```

The exact installed harness path is illustrative and must follow the landed Runtime/image packaging. The important architecture is:

- repository/project content arrives as immutable graph input, not by `git clone`;
- the reviewed project is data to the automated reviewer, not the executable source of the checker that can approve itself;
- no `GIT_TOKEN` exists merely to let the reviewer read the repo it is already reviewing;
- network authority is for the remote agent/model service only;
- the only secret needed by a given reviewer Runtime is that review service's credential;
- the review harness and reviewer adapter are part of/pinned by the Runtime realization rather than downloaded through unversioned `npx -y` or executed from the reviewed tree;
- output is one review candidate whose final repository identity is assigned only after trusted provenance is attached;
- finalization must retrieve the candidate from GIWRI's immutable storage using the recorded `round` slot content reference before attaching that Waking identity.

The current network grant is coarse rather than destination-filtered. Documentation must therefore say the Waking uses the minimum **currently expressible declared GIWRI authority**, not claim destination-level network least authority GIWRI has not implemented.

### Reviewer interchangeability

Different agent implementations remain different declared Runtimes/harnesses under one process contract. Until typed Ritual arguments and conditional selection exist, changing the selected/default reviewer Runtime is a Ritual-definition change and therefore a new RitualRevision; do not describe it as a free invocation-time switch on one pinned definition.

For acceptance testing, run independent round candidates against the **same exact project snapshot** with at least two reviewer Runtimes and validate each separately. Do not append two independent reviews as fake sequential rounds merely to prove provider interchangeability.

### Eventual recurrent form

Once bounded recurrence/Vigils exist, the same review operation may be revisited as new Activations. A finalized round file from one visit is ordinary immutable graph data and may be bound into the next visit alongside the exact immutable project state to be reviewed. Admission `project.capture` remains the instance-initial snapshot; automated revisions pass their new immutable project output forward directly, while human/Vigil edits to mutable host state require an explicit Capture before recurrence continues. Nothing about the current round-file format has to change for this.

The eventual orchestration is approximately:

```text
review -> finalize immutable round -> assess -> revise -> immutable project state -> revenant review
   |                                     |                                             ^
   +-- converged -> complete             +-- unmeasured premise -> optional Vigil       |
   +-- budget exhausted -> Vigil -> [optional host edits] -> explicit Capture -----------+
                                              (spike approved -> spike evidence bound in)
```

The optional Vigil on the assessment edge is the §2 spike branch; the mandatory one on budget exhaustion is unchanged.

The exact in-graph placement of finalization/provenance projection and the authored cyclic/revenant slot-reference syntax wait for M8's planned recurrence/Vigil surface. Failure to automate those placements before recurrence/Vigil/provenance support exists is unimplemented planned work, not evidence that the round-file architecture is deficient.

---

## 9. Future evolution: typed Ritual arguments

Typed named Ritual arguments are an explicit direction for this workflow, but they are a **separate architecture/implementation plan** and are not designed or implemented here.

The intended general capability is that a Ritual can declare named invocation parameters that are required or optional, typed, validated, pinned in effective GraphInstance configuration, and usable by graph/control/computation.

Examples of useful future argument shapes include:

```text
string
bool
integer / number
enum
```

with constraints/defaults where justified.

For plan review, natural future arguments include:

```text
plan                 string/path-like semantic argument
review_prompt        optional string
reviewer             enum { claude, codex, gemini, ... }
max_review_rounds    positive integer, tentative default 10
workers              positive integer
```

More generally the same facility should support worker counts, hard budgets, numeric values piped into computations, strings used as prompts, and enums that select declared control branches.

The intended separation is:

```text
Runtime definition
    executable machinery + ambient authority

Ritual argument
    semantic invocation parameter

GraphInstance effective configuration
    exact resolved argument values
```

Arguments must not be smuggled into Runtime `env` simply because processes eventually consume some of them.

A future parameterized review Ritual could use `reviewer` to select among declared reviewer branches/Runtimes and `max_review_rounds` as the hard recurrence budget without editing the Ritual definition for each invocation. The separate Ritual-arguments plan must settle argument identity, defaults, normalization, control predicates, interpolation/binding into Summons, reuse/fault-locus effects, and secret exclusions before this plan relies on that surface.

This plan records only the evolution direction so the temporary fixed configuration is not mistaken for the desired final ergonomics.

---

## 10. Agent-neutral repository instructions

`CLAUDE.md` is already largely generic in content. This plan moves the canonical instructions to `AGENTS.md` and leaves `CLAUDE.md` as a symlink for tool compatibility, provided repository/tooling checks demonstrate symlink behavior is acceptable in supported environments.

Any tool-specific instruction that is actually required should be isolated as an adapter note rather than redefining the general process.

`CONTRIBUTING.md` gains the requirement that an implementation plan claimed as reviewed has a review directory whose final state passes the trusted verifier equivalent of:

```text
verify-plan-review.sh --require-converged --require-ci-verifiable --require-current-plan
```

The contribution rule explicitly states that a human may perform the process without any agent tooling.

---

## 11. Implementation sequence

Every implementation slice is red-first. Shell scripts are tested by `.test.sh` companions following the `architecture-check.test.sh` precedent. No Rust changes are made in this plan; the storage/Publish prerequisite R2 depends on is `agent-plans/2026-08-30-content-index-and-file-publish-plan.md`, with its own Rust gate. If implementation discovers a Rust change is needed *inside* this plan, stop and update/reauthorize rather than silently broadening scope.

### R0 — process, immutable round schema, verifier, add-round

- [x] Write failing `scripts/verify-plan-review.test.sh` cases first. Cover at minimum: valid multi-round convergence; filename SHA-256 matching exact stored bytes; changed whitespace changing the raw-file hash without breaking schema interpretation; bad predecessor hash; malformed JSON/schema; wrong/unsupported process version; missing/gapped/duplicate round numbers; unknown vocabularies; duplicate finding ids; impossible/unknown lifecycle transitions; reopened finding that remains outstanding; false `converged` verdict; source quote mismatch; doc heading/quote mismatch; plan `content_hash` mismatch; review-content normalization accepting only status/check/deferred-marker bookkeeping; substantive prose/checklist change invalidating current-plan freshness; Capture-only round accepted structurally/convergently but refused by `--require-ci-verifiable`; a CRLF-mangled round failing with a line-ending diagnostic; a proposed Git revision whose pristine re-capture digest differs being refused attachment; `--candidate` accepting an unlinked finalized round and rejecting one placed in a `.review/` line; malicious path/revision/string inputs; proof that `command` evidence is never executed; and one case per §6 pre-parse resource limit (round-file count, per-file size, total directory size, JSON nesting depth, findings-per-round, evidence-per-finding, string length) each refused with a diagnostic naming the limit before any `jq` parse of the offending content.
- [x] Implement the §6 pre-parse resource-limit pass as the verifier's first stage: named, tunable constants at the top of the script; file-count/size checks via `find`/`stat` before any parse; a bounded non-recursive-descent structural pass enforcing nesting depth and string length; a single bounded `jq` query per file enforcing findings/evidence counts before whole-history reconstruction runs; and no round file parsed more than once per invocation.
- [x] Add the §6 plan-layout check to the verifier (`## Review history` last H2; residue lexicon above it; reference-free checklist items) with failing tests first: a plan carrying a finding id in a design paragraph, one carrying `see Review history` in a ticked item, one whose history section is not last, and a compliant plan whose history section is dense with ids.
- [x] Write `workflows/plan-review/PROCESS.md` from §2 and pin an explicit process/schema version relationship. Include the plan-layout rule (§2 "Plan layout") and round step 10. Include the between-rounds response-options requirement, the convergence-assessment signal table and its recommendation vocabulary, and the spike branch as prose; state plainly which parts the `plan-review-round/1` schema and verifier do not yet carry (response reasoning, second-order attribution, spike resolution) so a reader does not look for fields that are not there.
- [x] Write `workflows/plan-review/round.schema.json` for one round body, including the process-version field and documenting the frozen serialization convention beside it. Do not add a self-hash field or restrict ordinary JSON merely to emulate JCS.
- [x] Add `.gitattributes` declaring only immutable review artifacts byte-exact (`agent-plans/*.review/*.json -text` and `workflows/plan-review/acceptance/**/*.json -text`), with a test proving a CRLF-mangled round fails verification with a line-ending diagnostic.
- [x] Implement the narrow plan review-content normalization once, with shared tests consumed by verifier/add-round. Keep it explicitly separate from GIWRI canonical semantic encoding.
- [x] Implement `scripts/verify-plan-review.sh` with raw-file hashing, predecessor linkage, whole-history finding-state reconstruction, process/schema validation, `--require-converged`, `--require-ci-verifiable`, `--require-current-plan`, and `--candidate` for a single unlinked finalized round.
- [x] Add a reporting-only `--assess` mode printing the §2 convergence signals derivable from round files alone (blocking per round, new findings per round, premise failures as `rejected` transitions) over the whole line, with a test on the multi-round fixture; it never fails verification. Second-order share and checklist-count trend are out of this item's scope: they need the attribution fields noted in §2 for a later record revision.
- [x] Define the trusted-verifier bootstrap rule for CI per §3.5: base-branch workflow on `pull_request_target`, PR head checked out as data into a subdirectory, base-branch verifier run over it, nothing from the PR executed, `contents: read`; candidate changes cannot lower their own review gate; process/verifier changes are validated under the preceding trusted/base version before promotion.
- [x] Implement `scripts/plan-review-add-round.sh` as create-only addition of one `<NNNN>-<sha256>.json`: attach trusted available provenance, prove a proposed Git revision by §3.3's pristine-checkout re-capture, serialize once under the frozen convention, hash exact bytes, atomically create, and fully re-verify. Until file-or-tree Publish lands from the content-index plan, Waking-backed finalization remains gated because the exact harvested file cannot yet be retrieved through the public Publish surface without digest reimplementation.
- [ ] Add a reconstructed **fixture** from the payload-identity review only to the extent the historical rounds/citations can be represented truthfully. Label it reconstructed; do not call it Waking-produced or process-native evidence where it was not. _(deferred)_
- [x] Run architecture checks and every changed/new shell test.

### R1 — contribution convention and agent-neutral instructions

- [x] Move generic repository instructions to `AGENTS.md` and retain `CLAUDE.md` as a compatibility symlink only after a test/architecture check establishes that supported checkout/packaging environments preserve it acceptably; otherwise keep a minimal generated/checked compatibility file rather than assuming symlink portability.
- [x] Add `workflows/plan-review/` to the repository instruction index.
- [x] Add review verification as its own CI job in the §3.5 trusted shape — not inside the existing `pull_request` quality job, whose workflow file the PR controls. Every checked-in review directory verifies structurally; plans a PR claims as reviewed must pass the equivalent of `--require-converged --require-ci-verifiable --require-current-plan` without allowing that PR to redefine the checker used for itself. Keep it on a GitHub-hosted runner: it checks out untrusted content.
- [x] Harden that `pull_request_target` job as part of its contract, not as optional CI cleanup: `persist-credentials: false`; no PR-controlled submodule initialization; no LFS fetch unless explicitly justified and reviewed; third-party Actions pinned to immutable commit SHAs; and no PR-controlled executable cache/artifact/generated-tooling/dependency restoration into the trusted verifier path.
- [x] Add the human-executable contribution requirement to `CONTRIBUTING.md`.
- [x] Record the future typed-Ritual-arguments dependency/direction, including tentative `max_review_rounds = 10`, in the workflow README or appropriate planning index without inventing its syntax here.
- [x] Record that M8 owns the authored cyclic/revenant slot-reference syntax needed to bind prior-visit outputs into later visits; this workflow only requires exact immutable predecessor-value semantics and must not preempt that design with ad hoc syntax.
- [x] Record in the same README the two schema-revision candidates from §2 (`response` object on transitions; `introduced_by` attribution and `resolution: spike` on questions) and the optional spike-approval Vigil as M8 input, each as a documented direction with the §2 recommendation and reason — not as syntax.
- [ ] Run architecture checks and changed shell tests.

### R2 — GIWRI-native one-round Ritual, gated on `project.capture` implementation and machine-readable provenance

**Prerequisites:**

1. the accepted `giwri_schema = "0.3.0"` boundary-Summon/project-Capture work has landed and a command Summon can bind `project.capture` as ordinary immutable input;
2. the exact admission `project.capture` identity is available through a machine-readable inspection/event result that operator-side finalization can associate with the review Waking/GraphInstance;
3. `agent-plans/2026-08-30-content-index-and-file-publish-plan.md` has landed, so the exact immutable output/content identity already exposed for the review Activation's declared `round` slot can be used to retrieve that file through file-or-tree safe Publish without shell-side digest reimplementation.

Git correspondence needs nothing further: §3.3's pristine-checkout re-capture proves it with the existing `giwri capture --json` path.

- [ ] Re-read the landed `0.3.0` authored and inspection/provenance surfaces before writing Ritual syntax; do not copy the illustrative TOML above if implementation differs.
- [ ] Write the Runtime-provided review harness tests first using a fake reviewer adapter: exact project tree mounted at `/repo`; prior-round inputs where supplied; review-content and source-citation validation against that immutable tree; brief assembly; refusal of malformed reviewer output; one valid `/out/round-candidate.json` result.
- [ ] Define a small reviewer-adapter contract so the pinned harness invokes one stable interface while each Runtime image supplies the tool-specific implementation. Do not put arbitrary `REVIEWER="npx ..."` shell strings in Runtime `env`.
- [ ] Build reviewer Runtime images — one per supported reviewer, each with the pinned review harness, a pinned CLI version, and the reviewer-adapter contract installed — from checked-in reproducible build definitions, and pin each by digest in the Ritual. Do not execute the automated review harness from `/repo`, and do not use mutable `node:...` plus unversioned `npx -y` as acceptance evidence.
- [ ] Declare only the model/service credential each reviewer Runtime needs. Do not add a repository token: project content is already an immutable graph input.
- [ ] Write `workflows/plan-review/ritual.toml` and README under the landed surface.
- [ ] Run one candidate review against one exact captured project snapshot with at least two distinct reviewer Runtimes. Treat them as independent candidates for interchangeability evidence, not sequential rounds unless the second actually reviews a plan modified in response to the first.
- [ ] Store non-appended candidates under `workflows/plan-review/acceptance/<project-capture-or-sha>/<runtime>-<sha256>.json`, never in a plan's `.review/` directory. Verify each with trusted `verify-plan-review.sh --candidate <file>`, which checks a single finalized round's schema/process, raw-byte hash, and citations but skips predecessor linkage and round-number contiguity.
- [ ] Finalize acceptance candidates through add-round using machine-recorded Waking, harvested round-slot identity, and project-Capture provenance. Retrieve the candidate itself by Publishing the exact recorded `round` content reference into a fresh temporary path; do not trust a separately supplied file as proof of that Waking's output. Attach a Git revision only when §3.3's pristine-checkout re-capture proves correspondence.
- [ ] Record agent/model names as asserted metadata unless stronger provider evidence exists.
- [ ] Run architecture checks and the normal repository validation appropriate to files changed by this slice.

### R3 — final reconciliation

- [ ] Re-read `PROCESS.md`, schema, verifier, trusted-verifier bootstrap rule, README, contribution rule, and Ritual against landed behavior, including the landed file-or-tree Publish this plan consumes.
- [ ] Verify that generalized safe Publish can create one new hashed round **file** directly from its recorded immutable content reference without changing the round format or mutating earlier files.
- [ ] Verify that a finalized round file and the exact current immutable project state can be bound as ordinary immutable inputs to a later/revenant review Activation without any mutable review-history/project-state channel; admission `project.capture` remains instance-initial, automated revision outputs flow directly, and host edits after a Vigil require explicit Capture.
- [ ] Verify that future bounded recurrence can use tentative default 10 automated rounds and hand off to a Vigil without changing round semantics, and that the optional spike-approval Vigil of §2 composes as a second Vigil use on the assessment edge without a new artifact family; exact in-graph finalization placement and cyclic/revenant slot-reference syntax remain M8 recurrence/provenance implementation/design work rather than new blockers for the current one-round workflow.
- [ ] Verify that the typed-Ritual-arguments direction remains a documented dependency rather than accidentally being approximated with Runtime `env` or definition edits.
- [ ] Verify that no review-local hash is represented or documented as a GIWRI `ContentDigest`/canonical semantic identity.
- [ ] Verify that automated review/CI enforcement uses a pinned trusted harness/verifier rather than executable validation logic supplied by the reviewed project revision itself, including the §3.5 credential/submodule/LFS/action-pin/cache hardening.
- [ ] Run the full documentation/script validation gate; if any Rust changed unexpectedly, run the full Rust gate and update this plan's scope before claiming completion.

---

## 12. Non-goals and future boundary

- **No multi-round loop inside this plan's Ritual.** One GIWRI-native round per Activation is enough to prove the process. Multi-round orchestration waits for bounded recurrence/Vigils; the tentative future automated budget is 10 rounds before Vigil. When that surface exists, finalized round files and explicit immutable project states flow between revenant review Activations through ordinary immutable inputs.
- **No cyclic/revenant Summon slot syntax here.** M8 must define how authored recurrence refers to exact values/slots from prior visits while preserving causal explicitness and the prohibition on ambient "latest" lookup. This plan records the dataflow requirement only.
- **No separate mutable review-history subsystem.** The current immutable round files are intended to be the artifacts later recurrence carries forward.
- **No requirement to solve future in-graph finalization before the planned recurrence/Vigil/provenance surfaces exist.** The current operator-side finalizer proves the record shape; later automation may place an equivalent finalization step in the graph/control machinery without changing round semantics.
- **No typed Ritual arguments here.** They get a separate plan. This workflow is explicitly expected to evolve toward them.
- **No implementation or code-review workflow.** They reuse the process/record ideas through their own plans.
- **No new GIWRI review-round content domain.** Round files are ordinary files; their repository SHA-256 fingerprints and GIWRI file-content identities remain separate.
- **No storage or Publish implementation here.** The content index, `ContentRef`, and file-or-tree Publish are `agent-plans/2026-08-30-content-index-and-file-publish-plan.md`'s; this plan only consumes them.
- **No GitHub scaffolding beyond CI verification.** The review evidence is repository data, not a board/template system.
- **No review-quality score.** Citation integrity is not judgment quality.
- **No agent-specific process definitions.** Tool-native wrappers may invoke the process; they may not redefine it.
- **No clone/token workaround for `0.2.3`.** The self-review Ritual waits for project inputs rather than baking in a temporary architecture we intend to delete.
- **No automatic execution of evidence commands in CI.** Reproducibility evidence remains data unless another explicitly authorized workflow executes it.
- **No claim of fine-grained network least authority before the graduated network grant exists.**
- **No inference that current Git HEAD equals a prior Capture.** Correspondence is evidence that must be established — by the pristine-checkout re-capture of §3.3 — not guessed from temporal proximity or a clean worktree.
- **No automated budget enforcement before Vigils exist.** The tentative 10-round ceiling is a Vigil handoff and therefore depends on M8; until then the operator's loop simply stops and the operator is the Vigil.
- **No spike-approval Vigil, and no spike execution, inside this plan.** §2's spike branch is recorded so that M8's Vigil has an optional-branch use case; today a spike is authorized by the maintainer in words, runs as ordinary bounded work on its own branch, and its measured output enters the next round as `command` evidence.
- **No convergence gate.** The §2 assessment signals are reporting to a human; the verifier never fails a history because a count moved the wrong way. Convergence remains "no open findings and nothing new", and splitting a plan remains a maintainer decision.
- **No record revision here.** The response-options reasoning, second-order attribution, and spike resolution fields are recorded as recommended directions with reasons; the schema is revised only after the process has been run with those requirements in prose. `agent-plans/2026-09-24-plan-review-tooling-gaps.md` later changed `plan-review-round/1` in place, before any corpus required a migration, for the convergence assessment, a reviewer tier, dot-leading paths, and the review-content hash only; these three fields remain candidates for a later record revision.

---

## 13. Completion boundary

Complete when all of the following are true:

- `PROCESS.md` can be followed by a human with no agent and yields valid immutable round files;
- each round's exact stored bytes hash to the SHA-256 in its filename and every later round links to the exact prior file through `previous_round_hash`;
- round hashing never requires a second JCS/canonical semantic encoder and is documented as repository integrity rather than GIWRI semantic content identity;
- round records identify the governing process/schema contract and verifier behavior refuses unsupported versions rather than silently reinterpreting them;
- the verifier reconstructs finding lifecycle across the whole review line, including reopenings, and refuses false convergence;
- the verifier rejects a review history exceeding any §6 pre-parse resource limit (round-file count, per-file/total byte size, JSON nesting depth, findings-per-round, evidence-per-finding, string length) with a diagnostic naming the limit, before parsing the offending content, and never reparses a round file more than once per invocation;
- `--require-converged` expresses convergence alone, while `--require-ci-verifiable` separately expresses whether repository CI can mechanically re-check the evidence;
- repository evidence citations are mechanically checked against the exact reviewed snapshot wherever the verifier has authoritative access to those bytes;
- a GIWRI-native round records `project.capture` as authoritative reviewed input provenance and never invents Git correspondence from later `HEAD` state; where a Git revision is attached, a pristine checkout of it re-captures to the same `tree:` digest;
- Waking provenance is attached only when machine-readable GIWRI evidence identifies the exact harvested value from that review Activation's declared `round` output slot and finalization retrieves that value from GIWRI immutable storage rather than trusting unrelated local bytes;
- single-file Publish from the content-index plan can materialize the exact harvested review candidate named by `why waking`, closing the Waking-output provenance path without shell-side digest reimplementation;
- review-round/acceptance files, and only those intended immutable artifacts, are declared byte-exact in `.gitattributes` so raw-byte hashes survive checkout on supported hosts;
- the latest converged round binds to a `review_content_hash` that tolerates only mechanical plan-execution bookkeeping and becomes stale on substantive plan changes;
- a reconstructed historical fixture is labelled truthfully rather than presented as native Waking evidence;
- CI verifies checked-in review histories with a trusted/pinned verifier and requires converged, CI-verifiable, current-plan review where review is claimed;
- a candidate PR cannot weaken the verifier/process and use that weaker version to validate itself; process/verifier evolution is bootstrapped under the prior trusted version;
- the trusted `pull_request_target` verifier path uses no persisted checkout credential, PR-controlled submodule/LFS expansion, mutable third-party Action tag, or PR-controlled executable cache/artifact/generated-tooling/dependency restoration;
- generic instructions are consumable as `AGENTS.md` with a tested compatibility path for Claude-specific discovery;
- after `project.capture` lands, the GIWRI-native review Summon consumes the GIWRI project's immutable captured files directly rather than cloning the repository;
- no repository token exists merely to read those project inputs;
- reviewer Runtime/harness versions used as acceptance evidence are pinned/inspectable and the automated harness executes from that trusted Runtime rather than from the reviewed project tree;
- at least two reviewer Runtimes can execute the same one-round process against the same captured project snapshot and emit independently valid candidates;
- finalized Waking-produced rounds distinguish raw round-file hash, ordinary GIWRI harvested-file identity, Waking observation identity, project-Capture identity, optional verified Git provenance, and asserted reviewer/model metadata;
- later safe Publish can add a new round file without rewriting existing review history;
- later revenant review Activations consume both prior finalized review history and the exact current immutable project state through explicit value bindings; admission `project.capture` never refreshes, automated revisions produce the next immutable state directly, and host edits after a Vigil re-enter only through explicit Capture;
- later bounded recurrence/Vigils can orchestrate repeated rounds with a tentative default ceiling of 10 automated rounds before Vigil without changing `PROCESS.md` or round semantics;
- M8 owns the exact authored cyclic/revenant slot-reference syntax and must preserve explicit causal value selection rather than ambient "latest" discovery;
- exact automation of the finalization step may wait for those planned recurrence/provenance surfaces and is not treated as a separate blocker for the current one-round workflow;
- typed named Ritual arguments are explicitly recorded as the intended future parameterization mechanism for reviewer choice, prompts, worker counts, numeric computation inputs, and hard round budgets, without this plan inventing their syntax or identity rules;
- `PROCESS.md` carries the between-rounds response-options requirement, the convergence-assessment signals and recommendation vocabulary, and the spike branch as prose; the verifier reports the derivable signals without gating on them; and the schema-revision candidates and spike-approval Vigil are documented directions rather than implemented fields or surfaces.
