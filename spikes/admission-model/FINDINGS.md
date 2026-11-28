# Admission reference model: findings

**Spike:** `agent-plans/2026-11-07-admission-reference-model-spike.md`, authorized 2026-11-07.
**Specification modelled:** `agent-plans/2026-11-07-consumer-declared-admission.md`.
- §§1–6 record the first run, against revision 3.
- §7 records phase 0.2a, the re-run against revision 4.
- §8 records phase 0.2c, the verification of revision 5.
- §9 records phase 0.2e, the verification of revision 6.
- §10 records phase 0.2g, the verification of revision 7.
- §11 records phase 0.5, the verification of revision 8, with a convergence summary across all runs.
- §12 records phase 0.5b, the verification of revision 8.1.
- §13 records phase 0.5d, the verification of revision 8.2.
- §14 records phase 0.5f, the verification of revision 8.3. Read it first.

**Model:** `spikes/admission-model/` is a throwaway, `std`-only crate with its own workspace. Run it with `CARGO_TARGET_DIR=$HOME/.cache/giwri-spike-target cargo test`, which takes about four minutes.

Each finding has a test in `tests/findings.rs` (F1–F11), `tests/rev4_findings.rs` (N1–N5 under revision 4), `tests/rev5_findings.rs` (N1–N5 resolved, N2's crash model, R1–R5, all under `Config::rev5()`), `tests/rev6_findings.rs` (the revision-6 test set and S1–S5, under `Config::rev6()`), `tests/rev7_findings.rs` (S1–S5 resolved, T1–T4, under `Config::rev7()`), `tests/rev8_findings.rs` (cases 26–29, Mo6, U1–U5), `tests/rev81_findings.rs` (U1–U5 resolved, V1–V4, under `Config::rev8_1()`), `tests/rev82_findings.rs` (V1–V4 resolved, fixtures 31–33, W1–W5, under `Config::rev8_2()`), `tests/rev83_findings.rs` (W1–W5 resolved, fixtures 34–36, X1), `tests/rev4_cases.rs` (§11 cases 17–25) or `tests/mutations.rs`.
- Every interpretation choice is a named field of `src/config.rs`.
- `Config::default()` is now the revision-8.3 wording (`Config::rev8_3()`, §14), and `Config::rev8_2()` the revision-8.2 reading (§13); `Config::rev8_1()` is the revision-8.1 reading and `Config::rev8()` the revision-8 reading. Before §12, `Config::default()` was the revision-8 reading, and `Config::rev7()` the fifth run's revision-7 reading. `Config::rev8_literal()` and `Config::rev8_refined()` are this run's literal and refined variants (§11). `Config::rev6()` is the fourth run's revision-6 reading, `Config::rev5()` the third run's revision-5 reading, `Config::rev4()` the second run's revision-4 reading, and `Config::rev3()` the first run's revision-3 reading. `Config::rev4_refined()`, `Config::rev5_refined()` and `Config::rev7_refined()` add those runs' proposed refinements; the 0.2e refinements are single switches (§9, §10).
- `tests/survey.rs` compares the checker with exhaustive exploration on every case and prints the table in §11.5.

## 1. Summary (revision 3)

| # | Severity | Rule | One line |
|---|---|---|---|
| F1 | Major | §5.2 membership | Membership is not closed under nesting. A nested loop with a continuation-only member, such as §2.2's `fold`, is refused as `OverlappingLoops`. |
| F2 | Major | §4.3, the §4.4 ceiling, §5.2, §7.2 | An iteration-spanning side branch has root context. It is admitted once per visit in one scope, which breaks "at most once per scope" and the work ceiling. |
| F3 | Major | §5.4 rules 2, 3 and 5; §7.2 | Consumers of a side branch. Rule 2 is ambiguous. Even with that repaired, rule 3's uniqueness argument fails and the rule-5 join has no answer. The checker accepts. |
| F4 | Moderate | §6 claims; §5.5 entry decision scope | "Own or enclosing scope" misses consumers in deeper scopes, so facts become spurious `success` leaves. The scope of an entry's decision is unspecified. |
| F5 | Moderate | §4.4 rule 1, `previous`, `again` | "P's fact in visit n−1" is undefined when P is nested in an inner loop of the entry's loop. |
| F6 | Moderate | §4.8 merge precedence vs §4.1 | `cancelled` can be overridden by a later member result, so a pinned absence becomes stale. The checker accepts. |
| F7 | Minor | §4.4 vs §4.1 | The back-edge rule "decided by the decision point" refuses a deterministic input that §4.1 accepts. |
| F8 | Minor | §5.4 rule 3 wording | The direction of "leaves `L_P`" is ambiguous. Reading it in the walk's direction gives visit 1. |
| F9 | Minor | §6 `blocked` | The definition and its enumerated case disagree for a lead-in stranded by a gate decision. |
| F10 | Minor | §4.4 continuation-only | The added conjunct is "not exhausted", not "a continuation follows". A `fold` without `when` runs on `done` visits and leaves a `success` leaf. |
| F11 | Minor | §4.8/§7.3 timing flags vs property 3 | The flag over-approximates when the alphabet makes one suite the only possible stop trigger. That suite's report never varies, yet it is flagged. |

The plan's other claims held (§4). §5 lists what the model had to decide because the plan does not say.

## 2. Findings

### F1 (Major): §5.2 loop membership is not closed under nesting

**Rule.** §4.4 and §5.2 define the members of `E`'s loop as "`E`, plus every node on a skeleton path from `E` to the producer of one of `E`'s back-edge dependencies". The forest check then requires any two loops to be disjoint or nested.

**Failure.** Some members of an inner loop feed only the inner continuation. Such a member is on no path to the outer back edge, so it is an inner member but not an outer member. The inner loop is then not a subset of the outer one, and the Ritual is refused as `OverlappingLoops`.

**Minimal case** (`specimens::nested_review_loop`). Take §2.2's review loop (`review`, `decide`, and the continuation-only `fold`) and put it inside an outer loop: `round → review → decide → judge`, with `round`'s `again = judge: again`.
- The outer loop's members are `{round, review, decide, judge}`, which leaves out `fold`.
- The inner loop's members are `{review, decide, fold}`.
- The Ritual is refused.

**Collateral.**
- §2.3 passes only by accident. `split`'s `when = test_shards: pass` happens to put the suites on a path to `prep`'s back edge, through `split → … → review`.
- Two guardrail mutations that the spike plan expects to be refused for other reasons are refused as `OverlappingLoops` first: `split` without `when`, and `review` anchored on `implement.work`. In both, the suites leave `prep`'s membership.

**Refinement modelled** (`membership_closed = true`). When a loop's entry is a member of loop `L`, all of that loop's members join `L`, iterated to a fixpoint. Under it:
- the nested review loop is accepted, and every property holds;
- the two guardrails hit their intended refusals: `NonExclusiveAlternatives`, and `ExitNotGated` with `ExitNotExclusiveWithAgain`;
- exploration exhibits each defect: a `LoopVisitKey` conflict, and `review` admitted on every `implement` visit.

Revision 4 should define membership with nesting closure, or derive the forest from entries and their back-edge dependencies.

### F2 (Major): the iteration-spanning side branch has no per-visit scope

**Rule.** §7.2 says side branches "run once per visit by design". Fixture 5 makes `report` without `when` "a per-visit side branch". But under §5.2 a side branch is not a member, because it reaches no back-edge dependency. Its context is therefore the root (§5.2 "Scope").

**Failure** (`specimens::side_branch`, where `log` reads `review.notes`).
- `log` is admitted once per review visit, every time in the root scope, under a different anchor.
- The `AdmissionDecision` keys differ, so §5.5 is satisfied.
- But §4.3's "a Summon is admitted at most once per scope" fails, and so does spike property 1 (third clause). At `review` budget 3, `log` is admitted 3 times in scope root.
- The §4.4 work ceiling, "the product of its enclosing loops' maximum budgets", is 1 for `log`, but `log` runs `max_visits` times. The ceiling undercounts every side branch.
- The checker accepts the Ritual, because the abstract model sees one admission per scope.

**Needed in revision 4.** Choose one:
- give a side branch the scope of its frontier's visit, for identity and for the ceiling, without making it a member; or
- state that scope uniqueness holds per (scope, anchor), and count side branches in the ceiling.

F3 depends on this choice.

### F3 (Major): consumers of a side branch break rules 2, 3 and 5

**Minimal case** (`specimens::side_branch_join`). Add `sink`, which requires `log.out`, `report.out` and `review.notes`. Its frontier is `{log, report}`. The `review` budget is 2.

**(a) The literal reading of §5.4.**
- Rule 2 says `P` resolves to its Activation in the visit of `P`'s context "and only there". That assumes one Activation per visit.
- `log` has two Activations in root. So `sink`'s own frontier input is ambiguous (`ambiguous: log resolves to 2 facts`).
- In every two-round run, `sink` is never admitted.

**(b) With frontier inputs resolved to their anchor** (`frontier_inputs_use_anchor = true`).
- Rule 3's uniqueness argument is: "siblings are sequential and continuation exits are exclusive (§7.2), so the history leaves `L_P` at most once within `V`".
- That argument ignores side-branch exits, which §7.2 leaves unrestricted.
- The anchor `{log#1, report}` leaves the review loop twice: through visit 1 via `log#1`, and through visit 2 via `report`.
- Rule 5 then finds that `review.notes` resolves to two Activations (`join-disagreement: review`). That join is never admitted. It strands silently.
- The `{log#2, report}` join admits normally. So `sink` runs once, and only because the other pairing has no answer.

**The checker accepts both readings.** Rule 5 says "validation refuses a join where that cannot be proven", but neither §7.1 nor §7.2 gives a check that would refuse this join. That is a soundness gap for property 7.

**Needed in revision 4.**
- A rule that refuses joining a side-branch exit with any other exit of the same loop, or that defines which pairing is meant.
- A stated uniqueness precondition for rule 2.

### F4 (Moderate): §6 claims miss deeper consumers, and the entry decision's scope is unspecified

**Rule.**
- §6: a fact is claimed by "an `AdmissionDecision` in its own scope or any enclosing scope".
- §5.5 keys a decision by `scope path`, but never says what that path is for a loop entry. The entry's Activation lives in the new visit, while its `LoopVisit` is minted in the parent.

**Failure (a): the entry's decision is scoped to the new visit** (`entry_decision_scope = NewVisit`). Two kinds of fact are then unclaimed, and both become spurious `success` leaves in §2.2:
- every lead-in fact read by visit 1, for example `prepare.plan`, because `review#1` is nested in root rather than enclosing it;
- every `previous` source, for example `fold#1.plan`, because `review#2` is a sibling scope of `review#1`.

**Failure (b): the entry's decision is scoped to the parent** (the model's default). A fact consumed only by a member of an inner loop is still unclaimed. In `specimens::deep_consumer`, `outer#1:side` is read only by `ic` in `outer#1/inner#1`, and it becomes a `success` leaf.

**Refinement.** A decision claims everything it anchors on or consumes, in any scope (`claim_scope = Any`). That removes (b). The own-or-enclosing restriction protects nothing the model could find. §5.5 must also name the entry decision's scope.

### F5 (Moderate): back-edge lookups into nested loops are undefined

**Rule.** Rule 1 resolves a back-edge input to "P's fact in E's visit n−1". §4.4 uses the same wording for `previous`, and decision points evaluate `again` atoms in visit n.

**Failure.** When `P` is nested in an inner loop of `E`'s loop, visit n−1 holds one `P` per inner visit.
- Minimal case (`specimens::nested_back_edge`): the outer entry reads `ic.notes` optionally, and `ic` is the gate of an inner loop.
- With budgets outer 2 and inner 2, the resolution is ambiguous (`nested-visit-lookup: ic has 2 facts inside outer#1`).
- The checker accepts the Ritual.

**Refinement.** Descend through the inner loops by their exit, which applies rule 3 inside visit n−1 (`nested_lookup = ViaExitHistory`). Every property then holds. Revision 4 should adopt this, or refuse back-edge dependencies on producers inside nested loops.

### F6 (Moderate): merge precedence makes `cancelled` defeasible

**Rule.**
- §4.8: "a member's own recorded settlement wins over cancellation".
- §4.1: an optional input is decided when its producer is "settled or never admissible". The checker treats `cancelled` as settled.

**Failure** (`late_member_results = true`). The sequence is:
1. A member that was running at the stop is recorded `cancelled`.
2. A consumer anchored on the group result pins that member's artifact as absent.
3. The member's own result then merges in and stands.

Where it shows up:
- In `specimens::fail_fast_group`, `fixit`'s optional report reads are pinned absent, although their source exists at quiescence (`late-appearance: root:fixit input …`).
- In §2.3, the same thing happens to `implement`'s back-edge inputs `unit_tests.report` and the other suite reports.

The checker accepts both Rituals. The §4.8 "timing-dependent input" flag means "presence varies across runs". It does not cover "the pinned value contradicts the merged facts".

**Needed in revision 4.** Choose one:
- readers anchored after a `GroupStop` see the member as cancelled, whatever merges later (cancellation is final for consumers); or
- such reads wait for a member-final record.

### F7 (Minor): two definitions of when a back-edge input must be decided

**Rule.** §4.4 says a back-edge input is decided "by the decision point of visit n−1". §4.1 says it is decided at the anchor. For visit n, the anchor is the decision point plus the `previous` sources.

**Failure** (`specimens::back_edge_from_fold`, where `review` reads `fold.note` optionally).
- `fold` settles after the decision point (`decide`) but before visit n's anchor (`fold.plan`).
- Literal §4.4 refuses the input with `UndecidedBackEdgeInput`.
- Exploration finds the input deterministic in every run, so the refusal is imprecise.
- With `back_edge_decided = Anchor`, the input is accepted.

### F8 (Minor): rule 3's "leaves" has two readings

The anchor history is walked backward, so "leaves `L_P`" has two readings:
- the walk leaves `L_P` at visit 1, into the lead-in;
- the execution leaves `L_P` at the exiting visit.

Read in the walk's direction (`leave = WalkExit`), §2.2's `report` receives `prepare.plan` (round 1) after two rounds, instead of the deciding round's plan. The model uses the forward reading. The wording should say "the visit whose fact is consumed outside `L_P`".

### F9 (Minor): the `blocked` definition disagrees with its enumerated case

§6 defines `blocked` as "became impossible **only because** a co-requirement is final-absent". It then lists "a resolved lead-in of a loop whose visit 1 never came" as a `blocked` case.

Consider a lead-in stranded by a gate's decision, where the atom is false and nothing is absent. The minimal case is `specimens::gated_lead_in`: `review` has `when = gate: go`, and `gate` says `stop`. Under the definition, the lead-in is `success`, not `blocked`. Revision 4 must pick one.

### F10 (Minor): continuation-only skipping is weaker than "a continuation follows"

The conjunct that skipping adds is "this visit is not exhausted".
- A continuation-only Summon anchored at the decision point, but without `when`, still runs on non-final `done` visits (`specimens::fold_without_when`).
- Its output is then an unclaimed `success` leaf.
- §7.3 reports continuation-only Summons that run on the final visit, but not this case.

The conjunct could instead be "some `again` alternative holds on this visit, and the visit is not final".

### F11 (Minor): the timing-dependence flag is not exact

Property 3 requires the flagged inputs to be exactly the inputs that vary.

Suppose the declared alphabets let only `unit_tests` fail, as in the "two outer rounds" and "budgets 3" rows of §6. Then `unit_tests` is always the stop trigger, so it always settles, and its report never varies. The §4.8 flag still lists it (`implement` input 3 and `escalate` input 2).

When every suite can fail, the flag is exact. The rule is sound but alphabet-blind. This matters only if revision 4 wants `giwri check`'s list to be exact.

## 3. Review-finding mutations (spike plan §4)

All of them reproduce (`tests/mutations.rs`): each is refused statically, or it shows the defect under revision 2 and is fixed under revision 3.

| Case | Revision 2 behaviour | Revision 3 |
|---|---|---|
| M1: retry inputs as skeleton edges | `UnboundedCycle` on `plan ↔ plan_check` | Accepted: back-edge inputs are back-edge dependencies |
| M2: unscoped history | `prep#2/plan#1` receives `prep#1`'s `plan_check.notes` (stale) | Absent, and no stale input anywhere |
| M3: no `blocked` | A crashed `check` gives `{failure, success}` | `{failure, blocked}` |
| M4: joint-space exclusivity | `review-loop` and `feature` refused (`NonExclusiveAlternatives`) | The reachable-state analysis accepts both |
| Mo1: decision point = full frontier | `fold` runs on the final visit | `fold` is never admitted on the final visit |
| Mo2a: group body with triggers | Cohort bodies differ across orders, so admission is nondeterministic | `{outcome, n}` is order-free |
| Mo3: exact reuse without a varying input | Every run whose `job#1` is `retry` replays it until exhaustion | Refused (`ExactReuseWithoutVaryingInput`) |
| `"completed"` | Holds with a `contract_failed` member | Refused (`RemovedCountForm`) |
| `at-least`/`at-most` | Overlap at n = 0, and a gap at n = 200 for 50%/49% | `at-most` refused |

All the guardrail mutations are refused, and for each one exploration also exhibits the defect (§6):
- **`split` without `when`** and **`review` anchored on `implement.work`.** Under the literal membership these are refused as `OverlappingLoops` (F1). Under closed membership they get their intended codes. Exploration shows `LoopVisitKey` conflicts and the multi-admission.
- **`any` over parallel producers.** Refused with `NonExclusiveAlternatives`. Exploration shows `z` admitted twice.
- **A predicate naming a group member.** Refused with `PredicateNamesCohortMember`.
- **A non-optional back-edge input.** Refused with `NonOptionalBackEdgeInput`.
- **An optional input from a running loop member, or from a root side branch.** Refused with `UndecidedOptionalInput`. Exploration shows the input undecided at its anchor, and it varies without being flagged.
- **Parallel sibling loops.** Refused with `ParallelSiblingLoops`.
- **Overlapping loops.** Refused with `OverlappingLoops`.

## 4. Properties (spike plan §3) on the specimens

**Coverage.** The specimens are:
- §2.1;
- §2.2, at budgets 1–3, with and without a crashing `check`;
- §2.3, with an expansion over populations 0–3 and with a static two-member stand-in, plus suite crashes, at budgets up to 3;
- all three §2.4 examples;
- the lead-in chain and the two-branch lead-in;
- stateless retry, with and without `reuse` and `iteration.number`.

On every one of them, with the bounds in §6, properties 1–6 and 8 hold and the checker accepts. The exceptions are F2 and F3, which are side-branch specimens.

**Checked specimen claims.**
- **§2.1.**
  - `c` receives exactly the `a` that `b` consumed.
  - The evidence input is present under `slot_kind_mismatch` and absent under `slot_missing`.
  - A crash gives one `failure` leaf annotated "d required b.file", with no extra occurrence.
- **§2.2.**
  - `fold` is never admitted on a final visit.
  - `Exhaustion` is reachable at every budget, and `report` claims it.
  - `report` receives the deciding visit's plan.
  - Visit 1 receives `prepare.plan` through `initial`.
  - A crashed `check` gives exactly `{failure, blocked}`.
- **§2.3.**
  - `prep#k/plan#1` receives no notes, and its `initial` comes from `prep#k`'s brief.
  - `plan#2` receives `plan#1`'s notes.
  - `escalate`'s `test_shards.disposition` comes from the final implementation visit.
  - Outer exhaustion is an `exhausted` leaf.
  - No run receives a stale input.
- **Lead-ins.**
  - A failed lead-in mints no `LoopVisit`.
  - A lead-in input is read identically on every visit.
  - When one branch of a two-branch lead-in crashes, the resolved branch is `blocked`.

**Property 2.**
- With a fixed result oracle, every terminal state matches a canonical-order replay in four things: its admission keys, its alternatives, its `Exhaustion`/`GroupResult`/`GroupStop` records, and its cohort bodies.
- Only the set of cancelled members differs between runs.

**Property 3.**
- The inputs that vary are always among those §4.8 flags: `implement`'s and `escalate`'s optional member-report reads, and `fixit`'s.
- When every suite can fail, the varying set is exactly the flagged set (F11).

**Property 7.**
- **Soundness.** No accepted case shows a double admission, an undecided optional input, or a late appearance, except F2, F3 and F6. F5 is accepted and shows an ambiguity.
- **Precision.** Every specimen is accepted. The only spurious refusal found is F7.
- Every mutation is refused.

**Property 8.**
- `at-least X` and `fewer-than X` are exact complements for every n from 0 to 200. This holds for count thresholds 0–12 and for 14 percentages, including `66.5%` and `33.333%`.
- With `tolerate = "2%"`, the 3rd, 2nd and 1st `stop-on` result stops the group at n = 100, 50 and 10 respectively.
- At n = 3, a threshold of 66% needs 2 members and 67% needs 3.
- `"empty"` takes precedence at n = 0, and `"stopped"` comes first.
- The specimen cohorts are exclusive for every feasible n.
- Symmetry-reduced exploration of the fail-fast `shards` group at n = 100 gives one outcome per oracle multiset. That includes the plan's own unmatched example: 97 pass, 2 fail and 1 `input_conflicted`.

## 5. What the plan does not specify (decisions made, all switchable)

1. **`state.initial` sources are visit-1 requirements of an entry.** §5.3 lists only atoms, inputs and `previous`. §2.2's comment, "visit 1 runs when … `prepare.plan`, through `initial`", implies this.
2. **The definition of back-edge inputs is circular.** Back-edge inputs depend on membership, membership depends on the skeleton, and the skeleton depends on back-edge inputs. The model resolves this by reachability: an entry's input from `P` is a back-edge input if `P` is reachable from the entry without that edge. This is iterated to a fixpoint.
3. **The direction of the §5.1 "a site's template" edge.** The model uses site → template (the template reads `expansion.item`), template → Gather, and site → Gather.
4. **The scope of an `Exhaustion` fact.** It is the final visit, with the loop as its context. Path-based membership would place the node in the parent loop.
5. **Claims and leaves are per Activation.** A claim on any of an Activation's facts claims the whole Activation. The plan alternates between "artifact" and "Activation" wording.
6. **Order within a step.** In every fixpoint round, the model records `Exhaustion` before it evaluates admissions, so the continuation-only conjunct is never raced. The plan should state this order.
7. **Frontier inputs.** Literally, an input naming a frontier producer resolves by rules 1–3 (F3a). The refinement resolves it to the anchor fact.
8. **Rule 5 is evaluated per anchor fact.** Each anchor's own history is resolved separately, and the results must agree.
9. **A group occurrence is keyed by its members' common anchor.** `GroupResult` and `GroupStop` share that key, matching §4.8.
10. **"Fractions count against full membership, including cancelled members" is vacuous for count forms.** Count forms are evaluated only when no stop fired, and members are cancelled only after a stop. The rule matters only for `tolerate`.
11. **§7.1 abstraction choices.**
    - An outer fact that is not a skeleton ancestor of the scope's entry counts as undecided, which is conservative.
    - An inner loop is summarized by projecting all of its reachable states, not just its exit states, onto the nodes visible outside it. The projection keeps a "may still be admitted / never" flag for the decidedness check.
    - Cohort outcomes over expansions are nondeterministic choices, as the plan specifies.
    - This was precise enough for every specimen.
12. **Not modelled:**
    - ambiguous Wakings and the `held` class;
    - `attempt` atoms, `value` atoms, retries and Publish;
    - the derived live-frontier classes, except at quiescence, where "no claimant is active, admissible, waiting, or held" reduces to "nothing is pending, and the step is at its fixpoint";
    - deriving each Summon's result alphabet ("each failure disposition it can produce"): the alphabets are declared per specimen.

## 6. State-space sizes

The columns are:
- **States:** distinct canonical fact sets explored, memoized by a 128-bit fingerprint of the structurally interned state.
- **Varying:** the number of (consumer, input) pairs whose resolution differed between orders under the same oracle.
- **Abstract sizes:** the states per scope of the §7.1 checker. "Projected" is the summary that scope's parent sees.

The whole survey runs in 42 s with a 196 MB peak (`tests/survey.rs`, `cargo test --test survey -- --nocapture`).

| case | budgets | states | terminals | checker | exploration | varying | exactness | abstract sizes |
|---|---|---|---|---|---|---|---|---|
| repair | [] | 14 | 5 | accept | clean | 0 | flagged-not-varying {} | [("root", 15)] |
| review-loop | [("review", 3)] | 41 | 7 | accept | clean | 0 | flagged-not-varying {} | [("review", 68), ("review (projected)", 7), ("root", 15)] |
| feature (expansion, all suites fail) | [("prep", 1), ("plan", 2), ("implement", 2)] | 24079 | 5799 | accept | clean | 6 | flagged-not-varying {} | [("plan", 20), ("plan (projected)", 6), ("implement", 760), ("implement (projected)", 112), ("prep", 964), ("prep (projected)", 236), ("root", 322)] |
| feature (two outer rounds) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | flagged-not-varying {("escalate", 2), ("implement", 3)} | [("plan", 20), ("plan (projected)", 6), ("implement", 400), ("implement (projected)", 52), ("prep", 484), ("prep (projected)", 116), ("root", 142)] |
| feature (static group) | [("prep", 1), ("plan", 2), ("implement", 2)] | 21784 | 5046 | accept | clean | 6 | flagged-not-varying {} | [("plan", 20), ("plan (projected)", 6), ("implement", 848), ("implement (projected)", 111), ("prep", 956), ("prep (projected)", 234), ("root", 320)] |
| feature (crashes, pop≤3) | [("prep", 1), ("plan", 1), ("implement", 2)] | 233872 | 55762 | accept | clean | 6 | flagged-not-varying {} | [("plan", 20), ("plan (projected)", 6), ("implement", 1488), ("implement (projected)", 240), ("prep", 1988), ("prep (projected)", 492), ("root", 726)] |
| feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | flagged-not-varying {("escalate", 2), ("implement", 3)} | [("plan", 20), ("plan (projected)", 6), ("implement", 400), ("implement (projected)", 52), ("prep", 484), ("prep (projected)", 116), ("root", 142)] |
| reviewers | [] | 244 | 27 | accept | clean | 0 | flagged-not-varying {} | [("root", 181)] |
| shards pop≤4 | [] | 13071 | 3157 | accept | clean | 0 | flagged-not-varying {} | [("root", 9)] |
| votes pop≤4 | [] | 1569 | 121 | accept | clean | 0 | flagged-not-varying {} | [("root", 9)] |
| fail-fast group | [] | 157 | 38 | accept | clean | 3 | flagged-not-varying {} | [("root", 130)] |
| lead-in chain | [("review", 3)] | 26 | 6 | accept | clean | 0 | flagged-not-varying {} | [("review", 48), ("review (projected)", 6), ("root", 20)] |
| two-branch lead-in | [("review", 3)] | 34 | 7 | accept | clean | 0 | flagged-not-varying {} | [("review", 96), ("review (projected)", 6), ("root", 27)] |
| stateless retry | [("job", 3)] | 13 | 4 | accept | clean | 0 | flagged-not-varying {} | [("job", 12), ("job (projected)", 4), ("root", 8)] |
| retry + reuse + iteration | [("job", 3)] | 13 | 4 | accept | clean | 0 | flagged-not-varying {} | [("job", 12), ("job (projected)", 4), ("root", 8)] |
| F2 side branch | [("review", 3)] | 128 | 4 | accept | at-most-once×2; ceiling×2 | 0 | flagged-not-varying {} | [("review", 56), ("review (projected)", 6), ("root", 32)] |
| F3 side-branch join | [("review", 2)] | 57 | 3 | accept | at-most-once×1; ceiling×1; other×1 | 0 | flagged-not-varying {} | [("review", 56), ("review (projected)", 6), ("root", 36)] |
| F3 join (anchor inputs) | [("review", 2)] | 61 | 3 | accept | at-most-once×1; ceiling×1; other×1 | 0 | flagged-not-varying {} | [("review", 56), ("review (projected)", 6), ("root", 36)] |
| F5 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | other×1 | 0 | flagged-not-varying {} | [("inner", 20), ("inner (projected)", 5), ("outer", 56), ("outer (projected)", 5), ("root", 7)] |
| F6 late member results | [] | 445 | 92 | accept | undecided×3 | 3 | flagged-not-varying {} | [("root", 130)] |
| F7 back-edge from fold | [("review", 3)] | 29 | 4 | UndecidedBackEdgeInput | clean | 0 | flagged-not-varying {} | [("review", 56), ("review (projected)", 6), ("root", 14)] |
| F1 nested review (closed) | [("round", 2), ("review", 2)] | 77 | 21 | accept | clean | 0 | flagged-not-varying {} | [("review", 24), ("review (projected)", 6), ("round", 60), ("round (projected)", 5), ("root", 7)] |
| any over parallel | [] | 26 | 4 | NonExclusiveAlternatives | at-most-once×1; ceiling×1 | 0 | flagged-not-varying {} | [("root", 32)] |
| optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | flagged-not-varying {} | [("review", 156), ("review (projected)", 16), ("root", 32)] |
| optional from side branch | [("review", 2)] | 58 | 4 | UndecidedOptionalInput | at-most-once×1; ceiling×1; undecided×2; other×1; unflagged-varying {("report", 2)} | 1 | flagged-not-varying {} | [("review", 56), ("review (projected)", 6), ("root", 32)] |
| non-optional back-edge | [("review", 2)] | 2 | 1 | NonOptionalBackEdgeInput | clean | 0 | flagged-not-varying {} | [("review", 56), ("review (projected)", 6), ("root", 14)] |
| split without when (closed) | [("prep", 1), ("plan", 1), ("implement", 2)] | 10491 | 290 | ExitNotExclusiveWithAgain,NonExclusiveAlternatives,UndecidedBackEdgeInput,UndecidedBackEdgeInput,UndecidedBackEdgeInput,UndecidedBackEdgeInput,UndecidedBackEdgeInput,UndecidedOptionalInput | at-most-once×2; ceiling×2; undecided×2; other×1; unflagged-varying {("escalate", 5), ("implement", 6)} | 6 | flagged-not-varying {("escalate", 2), ("implement", 3)} | [("plan", 16), ("plan (projected)", 4), ("implement", 1208), ("implement (projected)", 228), ("prep", 1508), ("prep (projected)", 418), ("root", 596)] |
| review on implement.work (closed) | [("prep", 1), ("plan", 1), ("implement", 2)] | 2819 | 82 | ExitNotExclusiveWithAgain,ExitNotGated | at-most-once×2; ceiling×2; other×1 | 4 | flagged-not-varying {("escalate", 2), ("implement", 3)} | [("plan", 16), ("plan (projected)", 4), ("implement", 200), ("implement (projected)", 52), ("prep", 852), ("prep (projected)", 258), ("root", 432)] |
| Mo3 retry exact reuse | [("job", 3)] | 7 | 2 | ExactReuseWithoutVaryingInput | clean | 0 | flagged-not-varying {} | [("job", 12), ("job (projected)", 4), ("root", 8)] |

**For the §7.1 limit.**
- The abstract scopes stay small. For §2.3 there are at most 1,988 states per scope and 492 per projection, against up to 2.3·10⁵ explored states.
- The abstract checker does not grow with the budgets, because a visit is two booleans. It grows with the alphabets and the number of parallel members.
- Concrete exploration grows as a product across outer rounds. Two `prep` rounds with all three suites failable passed 1.2 GB without finishing, so the survey bounds §2.3 at the sizes shown.
- A documented limit of about 10⁵ abstract states per scope would leave two orders of magnitude of headroom over the specimens. The model refuses above `ABSTRACT_LIMIT` = 2,000,000.

## 7. Revision 4 re-run (phase 0.2a)

**Specification.** Plan revision 4 at `f2e4730a`. The later commit `bb11cc76` only adds the §7.4 topology documents, so no modelled rule changed. Line references below are to `bb11cc76`.

**Configuration.**
- `Config::default()` is the literal revision-4 reading. Where a revision-4 sentence has two readings, the default is the one under which the plan's own claims hold, and the other is a named setting. The only such case is `Recovery` (N2).
- `Config::rev3()` restores the first run's reading. Each F-test flips one field of the default back to its revision-3 value, so each defect is shown in isolation.
- `Config::rev4_refined()` is the default plus this run's proposed refinements for N1, N3 and N5.

**Added to the model.**
- **Attachment** (`engine::attachment_of`, `Model::ceiling_loops`).
  - Admission identity is per scope and attachment.
  - The work ceiling multiplies a side branch by the budgets of the loops it exits.
  - An attachment is an antichain of visit paths, because a join across sibling loops has no single deepest path.
- **Side branches** (`Model::side`, `side_loop`).
  - Rule 0 resolves a frontier producer to its anchor fact.
  - A side-branch producer outside the frontier resolves by rule 3, through the exiting visit of the loop it attaches to.
- **The single-attachment rule.**
  - It is a static check in the checker (`SingleAttachmentViolated`). It is built on the once-per-parent-visit gate outcomes of each loop, which the §7.1 analysis computes as "no reachable state has this outcome and a continuing decision point".
  - Exploration has a matching witness (`cross-attachment-join`): two anchors whose attachments pass through different visits of one loop that does not enclose the consumer.
- **"A continuation follows"**, for continuation-only Summons, in both the engine and the checker.
- **One final record per member.** A `cancelled` record is final and nothing merges over it. At the fact level, a launched member that is cancelled and one that never launched have the same record, so the model keeps one cancel event. "No launch after `GroupStop`" therefore shows up as: nothing settles after a cancel.
- **The timing flag over reachable states.** An optional input is flagged when its producer is `cancelled` in a reachable state that satisfies the alternative.
- **The lead-in leaf.** A gate-stranded lead-in is `success` under the definition. Revision 3's enumerated example is kept as `LeafRule::Rev3LeadInExample`.
- **A `LoopVisitKey` conflict witness.** The engine used to skip an entry once its visit existed, which hid a second decision for the same visit. It now evaluates every alternative, and records the conflict (N5). No earlier case changed.

### 7.1 F1–F11 under revision 4

All eleven are resolved under the defaults, and each one is still exhibited under its revision-3 setting (`tests/findings.rs`).

| # | Revision-4 rule | Under the defaults | Revision-3 setting, still exhibited |
|---|---|---|---|
| F1 | Membership closed under nesting | The nested review loop is accepted and clean. `split` without `when` and `review` on `implement.work` hit their intended codes | `membership_closed = false`: `OverlappingLoops` |
| F2 | Identity and ceiling per attachment | `log` has 3 Activations with attachments `review#1..3`, within the ceiling of 3. Worst case 10 | `AdmissionIdentity::Scope`: multi-admission ×3 and a ceiling breach |
| F3 | Rule 0, rule 3 for side branches, single-attachment rule | `sink` is refused (`SingleAttachmentViolated`). Exploration shows the `review#1`/`review#2` join the refusal is about. The same-visit join resolves with no ambiguity | `rev3()`: accepted, "log resolves to 2 facts". Rule 0 without the check: accepted, `join-disagreement` |
| F4 | Claims in any scope; entry decisions scoped to the parent | No spurious `success` leaf in `deep_consumer` or §2.2 | `OwnOrEnclosing` and `NewVisit`: spurious leaves |
| F5 | Descend by the exiting visit | `outer#2` receives the `ic` that `og` consumed, or the exhausted visit's `ic` (case 21) | `NestedVisitLookup::Literal`: `nested-visit-lookup` ambiguity |
| F6 | One final record | No late appearance in `fail_fast_group` or §2.3 | `MergePrecedence`: late appearances |
| F7 | Back-edge inputs decided at the anchor | `fold.note` is accepted and clean | `DecisionPoint`: `UndecidedBackEdgeInput` |
| F8 | "Exiting visit", in execution order | `report` receives the deciding visit's plan | `WalkExit`: it receives visit 1's plan |
| F9 | A gate-stranded lead-in is `success` | `left` is `success` under `gate: stop`. A crashed co-requirement still gives `blocked` | `Rev3LeadInExample`: `blocked` |
| F10 | "A continuation follows" | A `fold` without `when` runs only on visits that continue (case 25, budgets 1–3) | `NotExhausted`: `fold` runs on `done` visits, giving a `success` leaf |
| F11 | Reachable-state flag | Flagged equals varying on every row. `implement` input 3 is not flagged when `unit_tests` is the only possible trigger | `TimingFlag::Syntactic`: flagged but not varying, `{(escalate, 2), (implement, 3)}` |

### 7.2 New findings against revision 4

| # | Severity | Rule | One line |
|---|---|---|---|
| N1 | Major | §5.2 attachment and side branch; §5.4 rule 2; §4.4 ceiling | Attachment is not inherited. A consumer of a side branch attaches to the side branch's scope, so F2 recurs one step downstream. |
| N2 | Moderate | §4.8 Restrictions and final records | Recovery's `cancelled` is not conditioned on a `GroupStop`. Read literally, a coordinator crash changes the cohort outcome. Even when conditioned, recovery is a second writer for a launched member. |
| N3 | Minor | §5.4 rule 5 single-attachment | "Both must descend from ONE fact" refuses a join of two `any [done, exhausted]` consumers, although both always come from the exiting visit. |
| N4 | Minor | §4.4 work ceiling | A side branch anchored on a once-per-visit exit, such as `report` or `escalate`, is multiplied by the budgets of the loops it exits. |
| N5 | Moderate | §5.2 closure versus §7.2 rule 2 | Closure turns the overlapping-loops mutation into an accepted nesting. The outer `again` then reads a non-exit gate of the inner loop, which nothing refuses. |
| N6 | Minor | §5.3; §11 case 14 | Two revision-3 phrases survived the fold. |

#### N1 (Major): attachment is not inherited downstream of a side branch

**Rule.** §5.2 (line 840): "An admission's attachment is the deepest visit path among its anchor facts." The side-branch definition (line 843) is "a non-member whose frontier exits a loop". Rule 2 (line 880) relies on "only side branches attach more than once per scope".

**Failure** (`specimens::side_branch_chain`, `tests/rev4_findings.rs::n1_…`). Take F2's `log`, plus `log2` reading `log.out`, plus `tally` reading `log2.out` and `log.out`.
- `log2`'s only anchor fact is `log#k`. Its visit path, which is its scope, is root.
- `log2`'s frontier does not exit a loop, so `log2` is not a side branch, and it attaches to root.
- `log2` is admitted once per review visit, each time with attachment root. That is two admissions per (scope, attachment) at budget 2, and the ceiling of 1 is breached.
- `tally` inherits the same defect.
- The checker accepts. This is F2 again, one step downstream, and rule 2's uniqueness premise is false for `log2`.

**Refinement** (`AttachmentRule::Inherited`). Each anchor contributes its own attachment, and a consumer whose frontier holds a side-branch fact is itself a side branch, with that side branch's exits. Then:
- the chain is clean;
- rule 3 for side-branch producers works: `tally`'s non-frontier `log.out` is the `log` of its own attachment;
- with rule 2 for side branches instead, the same read is ambiguous.

**Secondary point.** A join of exits from two sequential sibling loops, such as a `plan` member and an `implement` exit, has two incomparable visit paths. So "the deepest visit path" is not one path. The model uses an antichain. The §7.4 overlay, which carries "its attachment", needs the same decision.

#### N2 (Moderate): recovery's `cancelled` versus one final record

**Rule.**
- §4.8 Restrictions (line 774): "Resume consults `GroupStop` before replaying any member. A member Activation with no Waking gets the final record `cancelled`. So does a launched Waking with no result…"
- §4.8 final records (lines 766–767): "the coordinator writes one only for a member that never launched … A Waking that recovery settles `cancelled` … gets that as its final record."

**Failure, reading 1** (`Recovery::Unconditional`, `n2_…`). The `cancelled` sentences carry no condition on a `GroupStop`. Model a crash and resume that cancels a pending member of `fail_fast_group` while no stop exists.
- No stop fired, so the count forms run over a `cancelled` member. `all pass` fails, and `suites` settles `group_outcome_unmatched` where a run without the crash says `pass`.
- Exploration shows `admitted-nondet×8`: cohort records, and admissions, differ from the canonical replay under the same oracle.
- That contradicts §4.7 ("members are cancelled only after a stop") and §4.8's determinism claim. The checker accepts.

**Reading 2** (the default, `AfterStopOnly`). Recovery cancels only under an existing `GroupStop`. Fact-level, this is an ordinary cancel, and every property holds. But the text still has two writers for a launched member's final record: its runner, and recovery when the runner's result is unknown. "The coordinator writes one only for a member that never launched … no total order needed" is false for this case. Keeping the late runner report "as provenance only" is a first-writer-wins precedence: the merge precedence that F6 removed, inverted. A same-key, different-body pair is a divergent claim.

**Needed.**
- Condition both recovery sentences on a `GroupStop` for the occurrence.
- Say which write is the final record when recovery and a runner race. For example, recovery may write only for a member that never launched. A launched Waking with an unknown result is then `held` (§6), not cancelled.

#### N3 (Minor): "one fact" refuses a join of two final consumers

**Rule.** §5.4 rule 5 (line 894): "Both must descend from one fact of `L` that occurs at most once per parent visit."

**Failure** (`specimens::final_join`, `n3_…`). `report` and `summary2` both use §2.2's `when = any [decide: done, exhausted review]`, and `archive` joins them.
- Statically, each descends from `decide: done` or from the exhaustion, never from one fact. So the literal check refuses (`SingleAttachmentViolated`).
- Exploration finds no cross-visit join. The refusal is spurious.
- A reachable-state reading would need per-run fact identity across visits, which the §7.1 abstraction (one visit, two booleans) does not have.

**Refinement** (`SingleAttachment::AnyOnceFact`). Require each frontier fact to descend from *some* once-per-parent-visit fact of `L`.
- This is sound. A once fact holds only on a visit with no continuation, which is `L`'s exiting visit within the parent visit, so all once facts lie in one visit.
- It accepts `archive`, and it still refuses F3's `sink`.

#### N4 (Minor): the ceiling overcounts once-per-visit exits

**Rule.** §4.4 (line 652): "its enclosing loops, plus, for a side branch, the loops it exits". By §5.2's definition, §2.2's `report` and §2.3's `escalate` and `deliver` are side branches.

**Effect** (`Model::worst_case`, `n4_…`).
- `report` counts 10 (`review`'s declared maximum) and runs at most once.
- `escalate` counts 5 × 10 = 50 and runs at most once per `prep` visit, so 5.
- In deeper nests the factor compounds, so a Ritual within its real worst case can be refused against the GraphInstance ceiling.

**Refinement.** Multiply only by the loops a side branch exits through a per-visit fact. A frontier that descends from a once-per-parent-visit fact (N3's predicate) adds no factor for that loop.

#### N5 (Moderate): closure makes an overlap into a nesting with an ungated outer decision

**Rule.**
- §5.2 closure (line 825).
- §4.4 "Producers inside nested loops" (line 615) lets an `again` atom name a producer inside a nested loop, resolved "by its exiting visit".
- §7.2 rule 2 (line 997) gates Summons that *reach* a continuation. An entry's own `again` atom is the continuation edge itself, so the rule does not plainly cover it.

**Failure** (`specimens::overlapping_loops`, `n5_…`). Take `la → lb → ga` with `la.again = ga: again`, and `lb → ga → gb` with `lb.again = gb: again`.
- Revision 3 refused this pair as `OverlappingLoops`. Under closure, `la ⊇ lb`, so it is a nesting, and the checker accepts.
- `ga` is a gate inside `lb` whose outcome does not exclude `lb`'s `again`. Every `lb` visit's `ga` is therefore a decision point for `la`.
- "The exiting visit" is undefined here. The only consumer outside `lb` is `la`'s decision itself.
- Exploration records two `Exhaustion` facts for `la#2`, and a second decision for the `LoopVisitKey` of `la#2` (`loopvisit-conflict`).

**Refinement** (`again_exit_gated`, code `AgainNotExitGated`). An `again` atom on a member of a nested loop must name a once-per-parent-visit outcome of that loop, or its exhaustion. This is §7.2 rule 2 applied to the continuation edge. It refuses the pair, and it accepts every specimen, including §2.3 and F5's case.

#### N6 (Minor, editorial): revision-3 text that survived the fold

- §5.3 Admission (line 858) still lists "for a continuation-only Summon, the visit is not exhausted". That is revision 3's conjunct, which §4.4 replaced with "a continuation follows" (F10).
- §11 case 14 (line 1285) still asks to cover "the member-result-wins merge", which §4.8 removed (F6).

### 7.3 What holds

**Specimens.** Every §2 specimen, every lead-in, the retry cases, and §11 cases 17–25 are accepted under the defaults, and properties 1–8 hold on each of them.
- None of the plan's specimens is wrongly refused.
- The only spurious refusal is N3's new `final_join`. It is not a plan specimen, but it uses the plan's own `report` idiom.
- `Config::rev4_refined()` refuses no specimen (`refinements_refuse_no_specimen`).

**Mutations.**
- All nine review-finding mutations still reproduce (`tests/mutations.rs`).
- Every guardrail mutation is refused with its intended code, and none as `OverlappingLoops`.
- Every refusal is either structural (`NonOptionalBackEdgeInput`, `ExactReuseWithoutVaryingInput`) or exhibited by exploration.
- The exception is `overlapping_loops`: it is now accepted (N5).

**Soundness (property 7).** Under the defaults, every accepted case explores clean, except three:
- N1's chain;
- N2 under its literal reading;
- N5's nesting.

**Precision.** The only spurious refusal is N3. F7's imprecision is gone.

**Property 3.** Flagged equals varying on every row under the defaults (F11).

**State space.** Every specimen's explored states, terminals and abstract sizes are identical to §6. The maxima are still 1,988 states per scope and 492 per projection (§2.3 with crashes), against 233,872 explored states. The 10⁵ limit keeps its headroom. The survey takes 58 s with a 218 MB peak, against 42 s for the first run's smaller survey.

### 7.4 Survey under revision 4

Rows marked "rev3:" use the revision-3 setting named in §7.1. N-rows use the default unless a refinement is named.

| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying |
|---|---|---|---|---|---|---|---|
| repair | [] | 14 | 5 | accept | clean | 0 | {} |
| review-loop | [("review", 3)] | 41 | 7 | accept | clean | 0 | {} |
| feature (expansion, all suites fail) | [("prep", 1), ("plan", 2), ("implement", 2)] | 24079 | 5799 | accept | clean | 6 | {} |
| feature (two outer rounds) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| feature (static group) | [("prep", 1), ("plan", 2), ("implement", 2)] | 21784 | 5046 | accept | clean | 6 | {} |
| feature (crashes, pop≤3) | [("prep", 1), ("plan", 1), ("implement", 2)] | 233872 | 55762 | accept | clean | 6 | {} |
| feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} |
| reviewers | [] | 244 | 27 | accept | clean | 0 | {} |
| shards pop≤4 | [] | 13071 | 3157 | accept | clean | 0 | {} |
| votes pop≤4 | [] | 1569 | 121 | accept | clean | 0 | {} |
| fail-fast group | [] | 157 | 38 | accept | clean | 3 | {} |
| lead-in chain | [("review", 3)] | 26 | 6 | accept | clean | 0 | {} |
| two-branch lead-in | [("review", 3)] | 34 | 7 | accept | clean | 0 | {} |
| gated lead-in | [("review", 2)] | 20 | 4 | accept | clean | 0 | {} |
| stateless retry | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| retry + reuse + iteration | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| 17 nested review loop | [("round", 2), ("review", 2)] | 77 | 21 | accept | clean | 0 | {} |
| 18 side branch | [("review", 3)] | 128 | 4 | accept | clean | 0 | {} |
| 19 side-branch join | [("review", 2)] | 61 | 3 | SingleAttachmentViolated | other×2 | 0 | {} |
| 20 deep consumer | [("outer", 2), ("inner", 2)] | 81 | 21 | accept | clean | 0 | {} |
| 21 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | clean | 0 | {} |
| 23 back-edge from fold | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| 25 fold without when | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| any over parallel | [] | 26 | 4 | NonExclusiveAlternatives | at-most-once×1; ceiling×1 | 0 | {} |
| optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| optional from side branch | [("review", 2)] | 66 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| non-optional back-edge | [("review", 2)] | 2 | 1 | NonOptionalBackEdgeInput | clean | 0 | {} |
| split without when | [("prep", 1), ("plan", 1), ("implement", 2)] | 10491 | 290 | ExitNotExclusiveWithAgain,NonExclusiveAlternatives,UndecidedBackEdgeInput,UndecidedOptionalInput | at-most-once×1; ceiling×2; undecided×2; other×1; unflagged-varying {("escalate", 5), ("implement", 6)} | 6 | {} |
| review on implement.work | [("prep", 1), ("plan", 1), ("implement", 2)] | 2819 | 82 | ExitNotExclusiveWithAgain,ExitNotGated | at-most-once×1; ceiling×2; other×1 | 4 | {} |
| Mo3 retry exact reuse | [("job", 3)] | 7 | 2 | ExactReuseWithoutVaryingInput | clean | 0 | {} |
| N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| N1 chain (inherited) | [("review", 2)] | 182 | 3 | accept | clean | 0 | {} |
| N2 recovery without stop | [] | 387 | 118 | accept | admitted-nondet×8 | 3 | {} |
| N3 final join (one fact) | [("review", 2)] | 29 | 3 | SingleAttachmentViolated | clean | 0 | {} |
| N3 final join (any once fact) | [("review", 2)] | 29 | 3 | accept | clean | 0 | {} |
| N5 overlapping pair, nested | [("la", 2), ("lb", 2)] | 590 | 73 | accept | at-most-once×1; other×1 | 0 | {} |
| N5 (again exit-gated) | [("la", 2), ("lb", 2)] | 590 | 73 | AgainNotExitGated | at-most-once×1; other×1 | 0 | {} |
| rev3: F2 side branch | [("review", 3)] | 128 | 4 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev3: F3 side-branch join | [("review", 2)] | 57 | 3 | accept | at-most-once×1; ceiling×1; other×2 | 0 | {} |
| rev3: F3 join (rule 0, no check) | [("review", 2)] | 61 | 3 | accept | other×2 | 0 | {} |
| rev3: F5 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | other×1 | 0 | {} |
| rev3: F6 merge precedence | [] | 445 | 92 | accept | undecided×3 | 3 | {} |
| rev3: F7 back-edge from fold | [("review", 3)] | 29 | 4 | UndecidedBackEdgeInput | clean | 0 | {} |
| rev3: two outer rounds (F11 flag) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {("escalate", 2), ("implement", 3)} |

## 8. Revision 5 verification (phase 0.2c)

**Specification.** Plan revision 5 at `eb76042e`. Line references below are to that commit.

**Configuration.**
- `Config::default()` is the literal revision-5 reading. `Config::rev4()` is the second run's default, unchanged, so each of N1–N5 is still shown under it. `Config::rev3()` is now built on `rev4()` and is otherwise unchanged.
- `Config::rev5_refined()` is the default plus this run's proposed refinements for R1–R3 (`PerScopeRule::EveryLoop`, `records_inherit`, `per_visit_gated`).
- Two revision-5 sentences have two readings, and the default is the literal one:
  - **Which attached visits must come from a once fact** (`PerScopeRule`). §5.2 normalizes an attachment to the deepest visit on each nesting chain (line 852), and then asks that "every attached visit comes from a once-per-parent-visit fact" (line 855). After normalization only the deepest visits are left, so the literal check covers only the deepest loops (`DeepestVisit`). R1 shows that this is unsound.
  - **Whether records pass attachments on** (`records_inherit`). Line 851 inherits from "the anchor *Activations*". A group result, a Gather result and an `Exhaustion` are not Activations. R2 shows the consequence.

**Added to the model.**
- **Attachment sets** (`AttachmentRule::Sets`, `Engine::attachment_sets`).
  - An Activation adds each anchor's visit path. If the anchor is an Activation, it also adds that anchor's attachment. That includes a loop entry's lead-in and an expansion member's site, which revision 4's model exempted.
  - Paths that name another visit of a loop enclosing the scope are dropped, such as an entry's anchor in visit n−1. The result is the antichain of deepest paths.
- **Per-scope and per-visit classification** (`checker::per_visit_loops`, `Model::classify`).
  - It is decided with the §7.1 analysis's once-per-parent-visit facts. An `Exhaustion` descends from its entry's lead-in, which `escalate` needs, because `implement`'s visit 1 attaches to a `plan` visit.
  - **Identity** (`AdmissionIdentity::ByClass`). A per-scope Summon is admitted at most once per scope, so property 1 now also checks the classification. A per-visit Summon is admitted at most once per attachment. A loop entry is at most once per visit whatever its class, because a `LoopVisitKey` carries no attachment.
  - **Rule 3 for a per-visit producer** filters its facts by the exiting visit of every loop its attachment names.
  - **Ceiling.** A per-scope Summon counts its enclosing loops. A per-visit Summon also counts each loop its attachment names.
- **Group occurrences.** There is one occurrence per common anchor (§4.8), so a group of per-visit members has one per attachment. Before, the model took the first member fact per scope.
- **§7.2 rule 1** (`AgainRule::OwnLevel`).
  - The checker refuses an `again` atom on a nested gate (`AgainNamesNestedGate`) and accepts a directly nested loop's `Exhaustion`.
  - Exploration runs `again = { exhausted = "inner" }` through the same decision-point code: `again_on_inner_exhaustion` explores clean.
- **N2: launch-or-cancel and crashes** (`MemberFinal::LaunchOrCancel`, `Recovery::Held`, `engine::Env`).
  - The member's key holds the first registered claim (`St::claims`). A different second claim is recorded in `St::conflicts` and has no effect.
  - Every final-record write is counted (`St::writes`).
  - `Ev::Crash` keeps facts and loses everything else. Then:
    - a launched member without a result is held;
    - under a `GroupStop`, an unlaunched member is claimed `cancelled` through its key;
    - without a `GroupStop`, nothing changes.
  - A held member's runner outcome may arrive later (`Settle`, or `Cancel(running)`), or never (`Ev::Lose`).
  - With `Env::divergent`, a stale coordinator may launch after the stop, and the other claim is attempted on every key.
  - **New properties** (`Props::final_records`): `two-writers`, `cancel-without-stop`, `claim-effect` (a record that contradicts the effective claim), and `result-before-final`. `Props::held_terminals` counts runs left open by a lost runner.
  - **Reduction.** Without `Env`, a stale launch is fact-equivalent to a launch before the stop, so it is not explored separately, and every specimen's state space is unchanged.

### 8.1 N1–N5 and F1–F11 under revision 5

`tests/rev5_findings.rs` shows each N-defect resolved under the defaults. `tests/rev4_findings.rs` shows each still exhibited under `Config::rev4()`.

| # | Revision-5 rule | Under the defaults | Under `rev4()`, still exhibited |
|---|---|---|---|
| N1 | Inherited attachment sets; per-visit class | `log`, `log2` and `tally` are per-visit. The chain is accepted and clean, and `tally`'s non-frontier `log.out` shares `tally`'s attachment | `multi-admission: log2 admitted 2 times in scope root`, ceiling ×2 |
| N2 | Launch-or-cancel key; held recovery | `fail_fast_group` with one crash and divergent claims: 11,155 states and 2,984 terminals, with every property holding (§8.2) | `AfterStopOnly`: `two-writers` (recovery's `cancelled`, then the runner). `Unconditional`: `cancel-without-stop`, and `suites` recorded differently ×8 |
| N3 | Rule 5: *some* once fact for each | `final_join` is accepted and clean. F3's `sink` is still refused | `SingleAttachmentViolated` |
| N4 | Ceiling by class | `report` 1, `escalate` 1, `deliver` 1. A side branch (`log`) still counts 10 | 10, 50, 5 |
| N5 | Rule 1 at the loop's own level | `overlapping_loops` is refused (`AgainNamesNestedGate`), and exploration shows the `two-exhaustions: la#2` the rule is about | Accepted |

F1–F11 are all still resolved under the defaults. Each is still exhibited under its revision-3 setting (`tests/findings.rs`, and the survey's `rev3:` rows, which are identical to §7.4).

### 8.2 N2: crash and recovery results

Specimen: `fail_fast_group` (three members, `stop-on` fail, tolerance 0), with at most one crash and every second claim (`n2_resolved_launch_or_cancel_and_held_recovery`).
- **Exactly one final record per member.** Every member whose runner is not lost has exactly one write. A lost one has none, and it stays pending.
- **No cancellation without a `GroupStop`.** There are no `cancel-without-stop` records, in crash runs or in crash-free runs.
- **Launch and cancel claims.** 2,394 terminals record a divergent claim. In every one, the record matches the effective claim:
  - a won cancel has `cancelled` written by the coordinator, and no runner record;
  - a won launch has only its runner's record.
- **Outcomes after recovery.** 2,138 terminals have a member held by the crash whose runner's outcome arrived afterwards. It became the one final record.
- **The group result waits.** In every terminal, the `suites` result exists exactly when no member's runner is lost. `result-before-final` never fires.
- **Liveness boundary (expected, not a defect).** 968 terminals stay open: a launched member's runner is lost in the crash, the member stays held, and the group result and everything downstream wait for an operator.
  - This is §4.8's stated trade (line 771) and §6's `held` class. A run is finished only when nothing is held, so no plan claim is violated.
  - Revision 4's recovery made progress here by writing `cancelled`. That was N2's second writer.
- **Determinism.** Every terminal without a lost runner matches the canonical crash-free replay under the same oracle. This is true of admissions, cohort records and stops.

### 8.3 New findings against revision 5

| # | Severity | Rule | One line |
|---|---|---|---|
| R1 | Major | §5.2 per-scope; §4.4 ceiling; §5.4 rule 2 | After normalization, a nested exit's attachment is one deepest visit, so its once fact proves per-scope only for the inner loop. An exit consumer at the root of an inner `Exhaustion` runs once per *outer* visit. |
| R2 | Moderate | §5.2 inheritance | Inheritance is from anchor Activations only. A consumer of a group result or a Gather result over per-visit members inherits nothing, so its admissions share one attachment. |
| R3 | Moderate | §5.2 "members are per-scope"; §7.2 rule 2; §5.4 rule 5 | A per-visit fact that is not a loop member can enter a later loop's body ungated. The member is admitted once per visit inside one loop visit. |
| R4 | Minor | §7.2 rule 1 (precision) | Rule 1 refuses an outer `again` on an inner gate outcome that excludes the inner `again`. Exploration finds nothing wrong with it. |
| R5 | Moderate | §4.8 launch-or-cancel; "divergent claim, handled as today" | The launch/cancel race is routine for independent coordinators, but its loser is a divergent claim, and today that stops projection for reconciliation. |
| R6 | Minor, editorial | §4.4 line 615; §4.8 line 764 | Two sentences contradict or blur the new rules. |

#### R1 (Major): the per-scope proof for a nested exit

**Rule.** §5.2 (lines 852, 855): normalization keeps "only the deeper" visit on a nesting chain. An exit consumer is per-scope when "every attached visit comes from a once-per-parent-visit fact". §4.4 (line 653) gives a per-scope Summon "the product of its *enclosing* loops' budgets".

**Failure** (`specimens::nested_exit`, `r1_…`). Take F5's `nested_back_edge`, where `og` reads `any [ic: ready, exhausted inner]` and may say `again`, and add a root Summon `esc` with `when = { exhausted = "inner" }`.
- `esc`'s attachment normalizes to `outer#k/inner#n`, one visit of `inner`, which comes from an `Exhaustion`. So it is per-scope, with a ceiling of 1.
- That `Exhaustion` is once per *`outer`* visit, and `outer` continues after it. With budgets 2 and 2, `esc` is admitted twice at the root: `multi-admission: esc admitted 2 times in scope root`, and the ceiling of 1 is breached.
- Rule 2's uniqueness premise is false for `esc`. The checker accepts.
- The same holds for an inner gate outcome that excludes the inner `again`, such as `when = ic: ready`.

**The other reading** (check every attached loop, with the plain once facts) is sound, but it makes §2.3's `escalate` per-visit, because `exhausted implement` is not a once fact *of `prep`*. Its ceiling is then 5 × 10 = 50, which is N4 again. Neither reading gives what line 653 says, "`escalate` counts once per parent visit".

**Refinement** (`PerScopeRule::EveryLoop`).
- Every loop the attachment names needs a once fact of *that* loop.
- A once fact is any fact visible in the loop's §7.1 scope that no reachable state has settled on a continuing visit. A nested loop's `Exhaustion` and nested gate outcomes count.
- The ceiling multiplies only by the loops that have none.
- Results:
  - `esc` is per-visit, with ceiling 3 (`outer`'s budget), and explores clean.
  - `escalate` and `deliver` stay per-scope with ceiling 1, because §7.1 shows that `exhausted implement` never co-occurs with `review: revise`.
  - The refinement refuses no specimen.

#### R2 (Moderate): attachment stops at a record

**Rule.** §5.2 (line 851): "It also adds every visit in the anchor *Activations'* own attachments."

**Failure** (`specimens::per_visit_cohorts`, `r2_…`).
- **Group.** Side branches `s1` and `s2` each read `review.notes`, and form the static group `g`. `tally` runs when `g` is `ok`.
- **Gather.** A per-visit expansion site `fan` over `log.out` has Gather `gw`, and `tally2` runs when `gw` is `ok`.
- There is one group occurrence per review visit. But `tally`'s only anchor is the group result, which is not an Activation, so `tally` inherits nothing: both admissions have attachment `root`.
- `tally` is per-visit by §5.2's other sentence: "every consumer of a per-visit Summon's facts is per-visit". That gives two admissions under one attachment, `multi-admission: tally admitted 2 times`, and the same for `tally2`. The checker accepts.
- An `Exhaustion` of a loop whose entry is per-visit would have the same gap (not separately modelled; see R3).
- Expansion members are fine: they anchor on the site's Activation.

**Refinement** (`records_inherit`). A group result, a Gather result and an `Exhaustion` pass on their anchors' attachments. The case is then clean. §4.8 should also say that a group occurrence of per-visit members is keyed per attachment. The common-anchor key already gives that.

#### R3 (Moderate): a per-visit fact can enter a loop body ungated

**Rule.**
- §5.2 (line 855): "Members and root Summons are per-scope."
- §7.2 rule 2 gates a Summon whose frontier includes a fact *of a member of `L`*.
- Rule 5 checks joins whose frontier facts' attachments share a loop.

**Failure** (`specimens::per_visit_member`, `r3_…`). After §2.2 plus the side branch `log`, add a later loop `q` whose entry reads only the capture, and a member `m2` reading `q.x` and `log.out`.
- `log` is not a member of `review`, so rule 2 does not apply to `m2`.
- `q`'s entry attaches to nothing, so rule 5 has no common loop to check.
- `m2` is per-visit, but it is a member. It runs once per review visit inside `q#1`, so `gq` settles twice.
- Exploration then shows the outcome N5 showed:
  - `loopvisit-conflict: q#2:q minted again under a different anchor`;
  - `two-exhaustions: q#2`;
  - in `q#2`, `cross-attachment-join: m2 joins review#1 and review#2`. `q#2` inherits `review#1` through its back edge.
- The checker accepts.

The direct shape is refused correctly. A later sibling loop's entry reading `log` is a continuation, so rule 2 refuses `log` (`per_visit_loop`: `ExitNotGated`).

**Refinement** (`per_visit_gated`, code `PerVisitReachesContinuation`). Refuse a per-visit Summon that can reach a continuation, which enforces line 855's claim. It refuses `m2` and `gq`, and no specimen.

#### R4 (Minor): rule 1 refuses a once-per-visit inner outcome

**Failure** (`specimens::again_on_inner_exit_gate`, `r4_…`). Set `outer.again = ic: restart`, where `ic` is the inner gate, and `restart` excludes the inner `again`.
- It holds at most once per `outer` visit, and exploration is clean.
- Rule 1 refuses it (`AgainNamesNestedGate`, the only refusal). Revision 4's refinement (`again_exit_gated`) accepted it.

The plan chose this deliberately. Its workaround, a direct member `og` that runs when `ic` is `restart` (`again_on_direct_member`), is accepted and clean. This is a precision note with a workaround, not a wrongly refused specimen.

#### R5 (Moderate): the launch-or-cancel race stops projection

**Rule.**
- §4.8 (lines 764–765): "The first one registered wins. A different second claim on the same key is a divergent claim, handled as today… coordinators still operate independently."
- Today (`docs/bounded-recurrence-v1-contract.md:152`), a divergent claim "is a divergent claim, not a replacement; projection stops for explicit reconciliation".

**Failure** (`r5_launch_cancel_race_without_crash`). With no crash at all, a coordinator that has not yet seen the `GroupStop` launches a member while another cancels it.
- The model confirms that the loser has no effect: one record, consistent with the winning claim. Every property holds.
- But in a fail-fast group this race is the expected result of independent coordinators, not an anomaly. "Handled as today" turns each occurrence into a stopped projection that waits for an operator.

**Needed.** The losing launch-or-cancel claim should be recorded as a preserved divergence that does not stop projection, because it changes no fact. Or the plan should restore revision 4's "launch authorization checks for a `GroupStop`" inside the claim's transaction.

#### R6 (Minor, editorial)

- **§4.4 line 615** still says "An `again` atom … may name a producer `P` inside a loop nested in `E`'s loop". §7.2 rule 1 (line 1016) now refuses exactly that, except for a directly nested `Exhaustion`.
- **§4.8 line 764** puts launch and cancel "on one key, that member's final-record key". Read literally, a launched member's runner record is then "a different second claim on the same key", which is divergent. The intent is that a won launch reserves the key for the runner's record. The model implements that intent.

### 8.4 What holds

**Specimens.** Every §2 specimen, lead-in, retry case and §11 case 17–25 is accepted and clean under the defaults.
- **No plan specimen is wrongly refused.** That includes §2.3: `prep.again = review: revise`, and `review`'s context is `prep`. `again_on_inner_exhaustion` and `again_on_direct_member` are accepted too.
- `Config::rev5_refined()` refuses no specimen either (`rev5_refuses_no_specimen`), and still refuses every mutation.

**Soundness (property 7).** Under the defaults, every accepted case explores clean except R1, R2 and R3.

**Precision.** The only spurious refusal is R4.

**Property 3.** Flagged equals varying on every default row.

**State space.** Every specimen row's explored states, terminals and abstract sizes equal §7.4. The maxima are still 1,988 states per scope and 492 per projection, against 233,872 explored states.

**Run.** 83 tests in about 110 s of wall time, including the build. The survey alone takes 80 s, and the peak is about 400 MB.

### 8.5 Survey under revision 5

Rows marked "rev4:" or "rev3:" use the named earlier setting. R-rows use the default unless a refinement is named. "Held terminals" are §8.2's liveness boundary, and "conflict terminals" are recorded divergent claims. Neither is a violation.

| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying |
|---|---|---|---|---|---|---|---|
| repair | [] | 14 | 5 | accept | clean | 0 | {} |
| review-loop | [("review", 3)] | 41 | 7 | accept | clean | 0 | {} |
| feature (expansion, all suites fail) | [("prep", 1), ("plan", 2), ("implement", 2)] | 24079 | 5799 | accept | clean | 6 | {} |
| feature (two outer rounds) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| feature (static group) | [("prep", 1), ("plan", 2), ("implement", 2)] | 21784 | 5046 | accept | clean | 6 | {} |
| feature (crashes, pop≤3) | [("prep", 1), ("plan", 1), ("implement", 2)] | 233872 | 55762 | accept | clean | 6 | {} |
| feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} |
| reviewers | [] | 244 | 27 | accept | clean | 0 | {} |
| shards pop≤4 | [] | 13071 | 3157 | accept | clean | 0 | {} |
| votes pop≤4 | [] | 1569 | 121 | accept | clean | 0 | {} |
| fail-fast group | [] | 157 | 38 | accept | clean | 3 | {} |
| lead-in chain | [("review", 3)] | 26 | 6 | accept | clean | 0 | {} |
| two-branch lead-in | [("review", 3)] | 34 | 7 | accept | clean | 0 | {} |
| gated lead-in | [("review", 2)] | 20 | 4 | accept | clean | 0 | {} |
| stateless retry | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| retry + reuse + iteration | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| 17 nested review loop | [("round", 2), ("review", 2)] | 77 | 21 | accept | clean | 0 | {} |
| 18 side branch | [("review", 3)] | 128 | 4 | accept | clean | 0 | {} |
| 19 side-branch join | [("review", 2)] | 61 | 3 | SingleAttachmentViolated | other×2 | 0 | {} |
| 20 deep consumer | [("outer", 2), ("inner", 2)] | 81 | 21 | accept | clean | 0 | {} |
| 21 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | clean | 0 | {} |
| 23 back-edge from fold | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| 25 fold without when | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| any over parallel | [] | 26 | 4 | NonExclusiveAlternatives | at-most-once×1; ceiling×1 | 0 | {} |
| optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| optional from side branch | [("review", 2)] | 66 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| non-optional back-edge | [("review", 2)] | 2 | 1 | NonOptionalBackEdgeInput | clean | 0 | {} |
| split without when | [("prep", 1), ("plan", 1), ("implement", 2)] | 10491 | 290 | ExitNotExclusiveWithAgain,NonExclusiveAlternatives,UndecidedBackEdgeInput,UndecidedOptionalInput | undecided×2; other×1; unflagged-varying {("escalate", 5), ("implement", 6)} | 6 | {} |
| review on implement.work | [("prep", 1), ("plan", 1), ("implement", 2)] | 2819 | 82 | ExitNotExclusiveWithAgain,ExitNotGated | other×1 | 4 | {} |
| Mo3 retry exact reuse | [("job", 3)] | 7 | 2 | ExactReuseWithoutVaryingInput | clean | 0 | {} |
| again on inner exhaustion | [("outer", 2), ("inner", 2)] | 23 | 5 | accept | clean | 0 | {} |
| again on a direct member | [("outer", 2), ("inner", 2)] | 52 | 13 | accept | clean | 0 | {} |
| N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | clean | 0 | {} |
| N2 fail-fast group, crash + divergent claims | [] | 11155 | 2984 | accept | (held terminals 968); (conflict terminals 2394) | 3 | {} |
| N3 final join | [("review", 2)] | 29 | 3 | accept | clean | 0 | {} |
| N5 overlapping pair (rule 1) | [("la", 2), ("lb", 2)] | 590 | 73 | AgainNamesNestedGate | at-most-once×1; other×1 | 0 | {} |
| R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | at-most-once×1; ceiling×1 | 0 | {} |
| R1 nested exit (every loop) | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} |
| R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | at-most-once×2 | 0 | {} |
| R2 (records inherit) | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} |
| R3 per-visit member | [("review", 2), ("q", 2)] | 2830 | 37 | accept | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} |
| R3 (per-visit gated) | [("review", 2), ("q", 2)] | 2830 | 37 | PerVisitReachesContinuation | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} |
| R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | AgainNamesNestedGate | clean | 0 | {} |
| feature, refinements (rev5_refined) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| rev4: N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev4: N2 crash (AfterStopOnly) | [] | 4081 | 962 | accept | final-records×3; (held terminals 296) | 3 | {} |
| rev4: N2 crash (Unconditional) | [] | 1299 | 348 | accept | admitted-nondet×8; final-records×9 | 3 | {} |
| rev4: N3 final join | [("review", 2)] | 29 | 3 | SingleAttachmentViolated | clean | 0 | {} |
| rev4: N5 overlapping pair, nested | [("la", 2), ("lb", 2)] | 590 | 73 | accept | at-most-once×1; other×1 | 0 | {} |
| rev3: F2 side branch | [("review", 3)] | 128 | 4 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev3: F3 side-branch join | [("review", 2)] | 57 | 3 | accept | at-most-once×1; ceiling×1; other×2 | 0 | {} |
| rev3: F3 join (rule 0, no check) | [("review", 2)] | 61 | 3 | accept | other×2 | 0 | {} |
| rev3: F5 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | other×1 | 0 | {} |
| rev3: F6 merge precedence | [] | 445 | 92 | accept | undecided×3 | 3 | {} |
| rev3: F7 back-edge from fold | [("review", 3)] | 29 | 4 | UndecidedBackEdgeInput | clean | 0 | {} |
| rev3: two outer rounds (F11 flag) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {("escalate", 2), ("implement", 3)} |

## 9. Revision 6 verification (phase 0.2e)

**Specification.** Plan revision 6 at `7a8ddb36`: §5.2 "Computed scope", §4.3 exclusivity per visit of scope, §4.4 `again` on nested producers and the ceiling by scope, §4.8 per-continuation claim registration, §5.4 rules 2, 3 and 5, §7.1's new checks, §7.2 rules 1 and 2, §12 Q7.

**Configuration.**
- `Config::default()` is the literal revision-6 reading. `Config::rev5()` is the previous default, unchanged, so R1–R5 still reproduce under it. `rev4()` and `rev3()` are unchanged. The single-field `rev3:` survey rows now flip `rev5()`, so they are identical to §8.5.
- The default path has no attachment: `ScopeRule::Computed`, `AttachmentRule::None`, `AdmissionIdentity::Scope` (at most once per visit of the node's scope), no side-branch flag, no single-attachment check. Its new switches are `uniform_lifting`, `AgainRule::Lifted` and `ClaimRegistration::PerContinuation`.
- This run's refinements are single switches: `alternatives_agree = false` (S1), `template_inputs_frontier = true` (S2), `exit_gate_lifted = true` (S4).

**Added to the model.**
- **Computed scope** (`Model::scope`, `Model::compute_scopes`, `checker::computed_scopes`).
  - Members keep their context, an `Exhaustion` has its loop, and a template has its site's scope. Every other node, including cohort results, Gathers and sites, gets the deepest lifted scope of its frontier facts.
  - A frontier fact is "producer settled with a result its alternative can anchor on": the atoms on it hold, and the slots the consumer requires exist.
  - It lifts out of loop `L` while no reachable §7.1 state of `L` has it settled on a continuing visit. A fact that `L`'s scope cannot see counts as not once.
  - Placement and the §7.1 analysis depend on each other, so the model iterates. It starts with every non-member at the root, where every fact it reads is visible to every loop's projection, and runs to a fixpoint. Each round settles one more skeleton layer. Every specimen converges.
- **Exits.** These are the loops a fact lifted out of: directly, or inherited from its producer's own frontier facts, through records and through a loop entry's lead-in. Inheritance through an entry's `again` alternatives drops loops inside the entry's own loop, because those exits belong to the previous visit's instances.
- **The revision-6 checks** (`checker::scope_checks`):
  - `ScopesNotOnOneChain`;
  - `AlternativeScopesDisagree`;
  - `ScopeInconsistent`, for members;
  - `UniformLiftingViolated`, §5.4 rule 5: for each loop, a frontier fact local to it plus another that lifted out of it;
  - §7.2 rule 1 by lifted scope;
  - §7.2 rule 2 in §5.2's terms: a non-member scoped to a loop reaches no later sibling's entry;
  - the §7.3 note "side branch, admitted once per visit of `L`".
- **The engine.**
  - It places, admits and resolves by `Model::scope`, and computes no attachment on the default path.
  - Rule 2 now covers side branches, because they live in their loop's visits. Rule 3 needs no side-branch case.
  - A template member waits for unresolved non-optional requirements, as every other admission does. Before, it was admitted with them absent; no specimen depended on that.
- **A new exploration witness.** `cross-visit-join` reports a consumer in visit path `S` that consumes an anchor or resolved input which came out of a different visit of a loop on `S`. It is computed by walking anchors from the facts alone. A loop entry's own loop, back-edge inputs and `state` reads are exempt, because by design they read visit n−1.
- **§4.8, revision 6.**
  - Under `PerContinuation`, a coordinator never registers a launch after a `GroupStop`.
  - `Env::divergent` now means one thing only: two independent coordinators' records for one continuation, merged (`Env::merged()`).

### 9.1 The side-branch and attachment test set under computed scope

Every case is resolved under the defaults (`tests/rev6_findings.rs`). Each is still exhibited under its old setting (`tests/findings.rs`, `rev4_findings.rs`, `rev5_findings.rs`).

| # | Revision 6 | Why, under scope | Old setting, still exhibited |
|---|---|---|---|
| F2 | `log` has scope `review`. It is admitted once per visit (`review#1..3:log`), with ceiling 10, and explores clean | `review.notes` settles on continuing visits, so it is not a once fact and does not lift. Rule 2 resolves `log` in its own visit | `scope = Membership`: `log` admitted 3 times in root, ceiling ×3 |
| F3 | `sink` is refused by `UniformLiftingViolated` alone | `log` stays local to `review`; `report`'s fact inherits the exit of `review` from `decide: done`. Without the rule, `sink`'s scope is `review`, and `review#1:sink` waits for `report` from `review#2`: `cross-visit-join: sink in review#1` | `rev5()`: `SingleAttachmentViolated`; `rev3()`: ambiguous; rule 0 without the check: `join-disagreement` |
| N1 chain | `log`, `log2` and `tally` all have scope `review`, and explore clean. `tally`'s non-frontier `log.out` is its own visit's `log` | Scope propagates by the same lifting rule: `log.out` is not a once fact either | `rev4()`: `log2` ×2 in root |
| N1 sibling join | Two exits: frontier `eb`, scope root, clean. Two side branches: `ScopesNotOnOneChain` (`la`, `lb`), and exploration shows the 2×2 admissions. `la`'s side branch with `lb`'s exit: scope `la`, `UniformLiftingViolated`, `cross-visit-join: join in la#1` | Sequential siblings never give two incomparable *frontier* exits. `eb` inherits `la`'s exit through `lb`'s lead-in, so revision 5's antichain question disappears | — (new specimen) |
| N3 | `final_join` is accepted and clean. `report`, `summary2` and `archive` are root | Both frontier facts lifted out of `review` | `rev4()`: `SingleAttachmentViolated` |
| N4 | `report` 1, `escalate` 1, `deliver` 1, `log` 10. `review` has scope `prep`, `split` has `implement` | The ceiling is the budgets on the scope chain. `exhausted implement` never co-occurs with `review: revise`, so it lifts past `prep` | `rev4()`: 10, 50 |
| N5 | `overlapping_loops` is refused (`AgainNamesNestedGate`, plus `ScopeInconsistent` on `la`), and exploration shows `two-exhaustions: la#2` | `ga: again` stays local to `lb`, which continues after it | `rev4()`: accepted |
| R1 | `esc` has scope `outer`, with ceiling 3 (`outer`'s budget). `escalate` stays at root. Clean | `exhausted inner` is a once fact of `inner`, but not of `outer`, whose `og` may say `again` after it | `rev5()`: `esc` ×2 in root |
| R2 | `s1`, `s2`, `g`, `tally`, `fan`, `w`, `gw` and `tally2` all have scope `review`. Clean | Records are nodes, and their facts settle on continuing visits | `rev5()`: `tally`, `tally2` ×2 |
| R3 | `m2` is refused by `ScopeInconsistent` ("anchor it on a once fact of `review`"). `per_visit_loop`'s `relog` too, plus `ExitNotGated` on `log` | `log` is local to `review`, which neither is nor encloses `q` | `rev5()`: accepted, `loopvisit-conflict: q#2` |
| R4 | `again_on_inner_exit_gate` is accepted and clean | `ic: restart` excludes `inner`'s `again`, so it lifts to `outer` | `rev5()`: `AgainNamesNestedGate` (spurious) |

**Scope consistency subsumes §7.2 rule 2 for members.** `split` without `when` and `review` on `implement.work` now also get `ScopeInconsistent` on `review`, beside their intended codes. In both, `review`'s frontier stays local to `implement`.

### 9.2 N2 under §4.8 revision 6

- **One coordinator, one crash** (`n2_single_coordinator_never_diverges`): 3,721 states and 884 terminals.
  - Every property holds, and there are no conflict terminals.
  - Each member that is not lost has exactly one final record, and no cancel happens without a stop.
  - 296 terminals are held: a lost runner, the expected liveness boundary of §8.2.
  - Recovered outcomes do occur.
  - Claims registered in order never race.
- **Merged coordinators' records** (`r5_divergent_claim_only_when_merging_coordinators`, `Env::merged()`): 1,345 states, and 234 terminals with a recorded divergent claim.
  - Every one still has exactly one final record, consistent with the effective claim.
  - The divergent claim exists only in this scenario. It is the case that stops projection for reconciliation (§12 Q7).
- **Revision 5** (`rev5()`, crash plus divergence) is unchanged from §8.5: 11,155 states.

### 9.3 New findings against revision 6

| # | Severity | Rule | One line |
|---|---|---|---|
| S1 | Minor (precision) | §5.2 "every alternative must give the same scope" | `report` (`any [done, exhausted review]`) inside a loop `round` that continues only after `done` lifts to `round` on one alternative and to the root on the other. It is refused, although the deepest scope explores clean. |
| S2 | Moderate | §5.2 non-members and templates; §5.4 rule 5 | A template's inputs are all non-frontier, so a template input lifted out of the member's visit escapes both scope consistency and uniform lifting. The `review#1` member consumes `review#2`'s `report`. |
| S3 | Minor | §5.2 once facts; §14 "deriving result alphabets" | Lifting, and therefore scope, identity path and ceiling, depends on derived failure alphabets. Whether `post`'s Runtime can crash moves `seen` between `job` and the root. |
| S4 | Minor (precision) | §7.2 rule 2 | Rule 2 still lists only the exited loop's own exit gates and exhaustion. An exit anchored on a nested loop's fact that lifts out of the exited loop is refused, although exploration is clean. R4 fixed this for rule 1 only. |
| S5 | Editorial | §7.2 rule 1 versus §7.3 | A fact that never occurs is vacuously a once fact and lifts to the root. An unsatisfiable `again` atom then reads as `UngatedAgain`. |

#### S1 (Minor, precision): alternatives that lift differently

**Case** (`specimens::alternatives_disagree`): §2.2's loop nested in `round`, where `judge` runs on `decide: done` only, and §2.2's `report`.
- `decide: done` lifts out of `review` and stops at `round`, because `judge: again` can follow it.
- `exhausted review` lifts out of `review`. `round` cannot continue after it (no `done`, so no `judge`), so it lifts to the root.

**Result.** The node is refused with `AlternativeScopesDisagree`, its only refusal. Exploration with `report` at the deeper scope is clean, and so is the refinement `alternatives_agree = false` (take the deepest). Either alternative fires at most once per `round` visit.

**Proposed.** Give the node the deepest lifted scope over all alternatives, which is one nesting chain. Require agreement only when the scopes are not on one chain. The plan's own `report` and §2.3's `implement` agree today: both alternatives lift to the root, and both to `prep`, respectively.

#### S2 (Moderate): a template input that crosses visits

**Case** (`specimens::template_cross_visit`).
- The side branch `log` (scope `review`) emits `fan`'s collection, so `fan`, `w` and `gw` have scope `review`.
- The template `w` also reads `report.out`: a root fact, produced on the exiting visit.

**Result.** Accepted. Exploration shows `cross-visit-join: w in review#1 consumes root:report from review#2`.
- The `review#1` member, its Gather, and `tally2` all wait for the end of the loop.
- For a Summon, the same pairing is refused: that is F3 and case 19.

**Why the rules miss it.**
- §4.9 item 2 says a template's other inputs "never give the template an admission of its own". So it has no frontier, and every revision-6 check reads only frontier facts.
- For Summons, "frontier facts only" is enough. A non-frontier requirement is a skeleton ancestor of a frontier one, whose exits it passes on. A template's inputs have no such frontier to pass through.
- The plan also never states a template's scope. §5.2 lists Summon, cohort result, Gather, site and `Exhaustion`. The model gives a template its site's scope.

**Proposed** (`template_inputs_frontier = true`): treat the site plus a template's non-optional inputs as the template's frontier, for scope consistency and uniform lifting. That refuses `w`, with `UniformLiftingViolated`, and no specimen. §5.2 should also say "a template has its site's scope".

#### S3 (Minor): scope follows derived failure alphabets

**Case** (`specimens::alphabet_lifting`).
- The stateless loop `job` continues on `g: retry`, or on `recover: retry`. `recover` runs after a crash of `aux` (before `g`) or of `post` (after `g: done`).
- `seen` takes `g: done`.

**Result.**
- If `post` can crash, `done` co-occurs with a continuation, so `seen` has scope `job`, with ceiling 3 (`job`'s budget).
- If it cannot, `done` is a once fact, and `seen` lifts to the root, with ceiling 1.
- Both are accepted and explore clean.

**Consequence.** Once facts are defined over reachable states, so a node's scope is a function of every producer's result alphabet. That alphabet includes the failure dispositions "it can produce", which §14 says the spike does not derive. A Runtime change, such as one that can now time out, moves an unrelated node's identity path, `why` and topology document (§7.4), and its ceiling.

**Proposed.** Either state that derived failure dispositions are part of the static topology, or compute lifting with every failure disposition assumed possible. That is sound and monotone: it only makes scopes deeper.

#### S4 (Minor, precision): rule 2 still lists only the loop's own gates

**Case** (`specimens::three_level_exit(false)`).
- The loops nest as `outer` ⊃ `mid` ⊃ `inner`. `mid`'s gate runs only on `ic: ready`, so `mid` cannot continue after `exhausted inner`.
- `og`, a member of `outer`, takes `any [mg: done, exhausted mid, exhausted inner]`.

**Result.** `og` is refused with `ExitNotGated` ("`og` exits `mid`…"), its only refusal. `exhausted inner` is neither `mid`'s exit gate nor `mid`'s exhaustion. Exploration is clean.
- The refinement `exit_gate_lifted = true` accepts any frontier fact that lifts out of the exited loop. That is a once fact of it, the same generalization R4 gave rule 1. It explores clean, and refuses no specimen.

**Two-level lifting itself works.**
- In `three_level_exit(true)`, `esc` (`exhausted inner`) stops at `mid`, with ceiling 4.
- In `three_level_exit(false)`, it lifts through `mid` and stops at `outer`, with ceiling 2.
- Both are clean.

#### S5 (Editorial): vacuous atoms and rule 1

The spike bounds §2.3 with restricted alphabets: `plan_revise = false` and `outer_revise = false` remove `revise`. So `plan.again = plan_check: revise` can never hold.
- Its fact is vacuously a once fact of every loop, lifts to the root, and rule 1 reports `UngatedAgain`.
- In the plan, §7.3 refuses that `again` as unsatisfiable. Rule 1's message would be wrong if it ran first.
- The model's rule 1 skips atoms that occur in no reachable state, and leaves them to §7.3, which it does not model; it records a note instead. The plan could say that §7.3 runs before §7.2 rule 1.

**Hunted and found sound.**
- **A back-edge input from a nested side branch** (`back_edge_from_nested_side_branch`). Here `iside` becomes a member of `outer` through `outer`'s optional input, but it reads `ic.notes` on every `inner` visit. It is refused with `ScopeInconsistent`, and exploration shows the multi-admission.
- **`state` reads.** A `state` or `iteration` read resolves to its loop's visit by rules 2–3, so it never crosses visits. The witness exempts only the entry's own `previous`.
- **§2.2 `report` and §2.3 `implement`.** Their alternatives agree: both lift to the root for `report`, and both to `prep` for `implement`.

### 9.4 What holds

- **Specimens.** Every §2 specimen, lead-in, retry case, cohort case, and §11 case 17–25 is accepted and explores clean under the defaults. Their states, terminals and abstract sizes are identical to §6, §7.4 and §8.5. The maxima are still 1,988 states per scope and 492 per projection.
- **No plan specimen is wrongly refused.** That includes §2.3: `review` has scope `prep`; `escalate` and `deliver` lift to the root.
- **Mutations.** Every mutation is still refused, with its intended code.
- **Soundness (property 7).** Under the defaults, every accepted row explores clean except S2.
- **Precision.** The spurious refusals are S1 and S4. Neither is a plan specimen. R4 is gone.
- **Property 3.** Flagged equals varying on every default row.
- **Does removing attachment simplify the model?**
  - Yes for the runtime: the engine's default path computes no per-Activation attachment. Admission identity is (scope path, anchors), rule 2 covers side branches, and rule 3 has no side-branch case. About 470 lines of attachment code are no longer executed by default:
    - in the engine, `attachment_of`, `attachment_sets`, `rule3_sets` and `cross_attachment`;
    - in the model, `attachments` and `classify`;
    - in the checker, `per_visit_loops`, `node_once`, `node_some` and `single_attachment`.
  - The engine gained only the 52-line exploration witness.
  - No for the validator: computed scope is about 550 new lines, all in the checker and the model. Lifting needs the §7.1 analysis per loop, which also has to keep its states, and placement then has to be iterated to a fixpoint. The complexity moved from runtime identity to static validation, where it is checkable once.
  - Configuration: the default path no longer depends on seven attachment switches (`admission_identity`, `attachment`, `side_branches_rule3`, `single_attachment`, `per_scope`, `records_inherit`, `per_visit_gated`). It depends on three new ones (`scope`, `uniform_lifting`, `claim_registration`), plus `again_rule = Lifted`, and three refinement switches for S1, S2 and S4. `Config` has 33 fields, up from 27, because every earlier reading is kept.
  - The code is not smaller, because the spike keeps rev3–rev5 executable.
- **Run.** 103 tests in 1 min 53 s of wall time, including the build. The survey alone takes 96 s. Peak RSS is about 220 MB, and the target directory is 863 MB.

### 9.5 Survey under revision 6

The survey's legend is as in §8.5. Rows marked "rev5:", "rev4:" or "rev3:" use the named earlier setting. S-rows name a refinement in parentheses.

| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying |
| repair | [] | 14 | 5 | accept | clean | 0 | {} |
| review-loop | [("review", 3)] | 41 | 7 | accept | clean | 0 | {} |
| feature (expansion, all suites fail) | [("prep", 1), ("plan", 2), ("implement", 2)] | 24079 | 5799 | accept | clean | 6 | {} |
| feature (two outer rounds) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| feature (static group) | [("prep", 1), ("plan", 2), ("implement", 2)] | 21784 | 5046 | accept | clean | 6 | {} |
| feature (crashes, pop≤3) | [("prep", 1), ("plan", 1), ("implement", 2)] | 233872 | 55762 | accept | clean | 6 | {} |
| feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} |
| reviewers | [] | 244 | 27 | accept | clean | 0 | {} |
| shards pop≤4 | [] | 13071 | 3157 | accept | clean | 0 | {} |
| votes pop≤4 | [] | 1569 | 121 | accept | clean | 0 | {} |
| fail-fast group | [] | 157 | 38 | accept | clean | 3 | {} |
| lead-in chain | [("review", 3)] | 26 | 6 | accept | clean | 0 | {} |
| two-branch lead-in | [("review", 3)] | 34 | 7 | accept | clean | 0 | {} |
| gated lead-in | [("review", 2)] | 20 | 4 | accept | clean | 0 | {} |
| stateless retry | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| retry + reuse + iteration | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| 17 nested review loop | [("round", 2), ("review", 2)] | 77 | 21 | accept | clean | 0 | {} |
| 18 side branch | [("review", 3)] | 128 | 4 | accept | clean | 0 | {} |
| 19 side-branch join | [("review", 2)] | 67 | 3 | UniformLiftingViolated | other×1 | 0 | {} |
| 20 deep consumer | [("outer", 2), ("inner", 2)] | 81 | 21 | accept | clean | 0 | {} |
| 21 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | clean | 0 | {} |
| 23 back-edge from fold | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| 25 fold without when | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| any over parallel | [] | 26 | 4 | NonExclusiveAlternatives | at-most-once×1; ceiling×1 | 0 | {} |
| optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| optional from side branch | [("review", 2)] | 66 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| non-optional back-edge | [("review", 2)] | 2 | 1 | NonOptionalBackEdgeInput | clean | 0 | {} |
| split without when | [("prep", 1), ("plan", 1), ("implement", 2)] | 10491 | 290 | ExitNotExclusiveWithAgain,NonExclusiveAlternatives,ScopeInconsistent,UndecidedBackEdgeInput,UndecidedOptionalInput | at-most-once×2; ceiling×2; undecided×2; other×1; unflagged-varying {("escalate", 5), ("implement", 6)} | 6 | {} |
| review on implement.work | [("prep", 1), ("plan", 1), ("implement", 2)] | 2819 | 82 | ExitNotExclusiveWithAgain,ExitNotGated,ScopeInconsistent | at-most-once×2; ceiling×2; other×1 | 4 | {} |
| Mo3 retry exact reuse | [("job", 3)] | 7 | 2 | ExactReuseWithoutVaryingInput | clean | 0 | {} |
| again on inner exhaustion | [("outer", 2), ("inner", 2)] | 23 | 5 | accept | clean | 0 | {} |
| again on a direct member | [("outer", 2), ("inner", 2)] | 52 | 13 | accept | clean | 0 | {} |
| N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | clean | 0 | {} |
| N1 sibling join, two exits | [("la", 2), ("lb", 2)] | 475 | 9 | accept | clean | 0 | {} |
| N1 sibling join, two side branches | [("la", 2), ("lb", 2)] | 832 | 9 | ScopesNotOnOneChain,UniformLiftingViolated | at-most-once×2; ceiling×1 | 0 | {} |
| N1 sibling join, side branch + later exit | [("la", 2), ("lb", 2)] | 485 | 9 | UniformLiftingViolated | other×1 | 0 | {} |
| N2 single coordinator, one crash | [] | 3721 | 884 | accept | (held terminals 296) | 3 | {} |
| R5 merged coordinators' records | [] | 1345 | 272 | accept | (conflict terminals 234) | 3 | {} |
| N3 final join | [("review", 2)] | 29 | 3 | accept | clean | 0 | {} |
| N5 overlapping pair (rule 1) | [("la", 2), ("lb", 2)] | 590 | 73 | AgainNamesNestedGate,ScopeInconsistent | at-most-once×1; other×1 | 0 | {} |
| R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} |
| R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} |
| R3 per-visit member | [("review", 2), ("q", 2)] | 2830 | 37 | ExitNotExclusiveWithAgain,ScopeInconsistent | at-most-once×5; admitted-nondet×7; ceiling×2; other×1 | 0 | {} |
| R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | accept | clean | 0 | {} |
| back-edge input from a nested side branch | [("outer", 2), ("inner", 2)] | 590 | 27 | ExitNotExclusiveWithAgain,ExitNotGated,ScopeInconsistent,UndecidedBackEdgeInput | at-most-once×2; ceiling×2; undecided×2; other×1; unflagged-varying {("outer", 2)} | 1 | {} |
| S1 alternatives disagree | [("round", 2), ("review", 2)] | 126 | 13 | AlternativeScopesDisagree | clean | 0 | {} |
| S1 (deepest) | [("round", 2), ("review", 2)] | 126 | 13 | accept | clean | 0 | {} |
| S2 template input across visits | [("review", 2)] | 82 | 3 | accept | other×1 | 0 | {} |
| S2 (template inputs as frontier) | [("review", 2)] | 82 | 3 | UniformLiftingViolated | other×1 | 0 | {} |
| S3 post can fail (seen in job) | [("job", 3)] | 484 | 66 | accept | clean | 0 | {} |
| S3 post cannot fail (seen at root) | [("job", 3)] | 92 | 22 | accept | clean | 0 | {} |
| three-level exit, mid continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 8104 | 903 | accept | clean | 0 | {} |
| S4 three-level exit, outer continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 1650 | 351 | ExitNotGated | clean | 0 | {} |
| S4 (rule 2 by lifting) | [("outer", 2), ("mid", 2), ("inner", 2)] | 1650 | 351 | accept | clean | 0 | {} |
| feature, revision-6 refinements | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| rev5: N2 crash + divergent claims | [] | 11155 | 2984 | accept | (held terminals 968); (conflict terminals 2394) | 3 | {} |
| rev5: R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | at-most-once×1; ceiling×1 | 0 | {} |
| rev5: R1 nested exit (every loop) | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} |
| rev5: R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | at-most-once×2 | 0 | {} |
| rev5: R2 (records inherit) | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} |
| rev5: R3 per-visit member | [("review", 2), ("q", 2)] | 2830 | 37 | accept | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} |
| rev5: R3 (per-visit gated) | [("review", 2), ("q", 2)] | 2830 | 37 | PerVisitReachesContinuation | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} |
| rev5: R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | AgainNamesNestedGate | clean | 0 | {} |
| rev5: feature, refinements (rev5_refined) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| rev4: N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev4: N2 crash (AfterStopOnly) | [] | 4081 | 962 | accept | final-records×3; (held terminals 296) | 3 | {} |
| rev4: N2 crash (Unconditional) | [] | 1299 | 348 | accept | admitted-nondet×8; final-records×9 | 3 | {} |
| rev4: N3 final join | [("review", 2)] | 29 | 3 | SingleAttachmentViolated | clean | 0 | {} |
| rev4: N5 overlapping pair, nested | [("la", 2), ("lb", 2)] | 590 | 73 | accept | at-most-once×1; other×1 | 0 | {} |
| rev3: F2 side branch | [("review", 3)] | 128 | 4 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev3: F3 side-branch join | [("review", 2)] | 57 | 3 | accept | at-most-once×1; ceiling×1; other×2 | 0 | {} |
| rev3: F3 join (rule 0, no check) | [("review", 2)] | 61 | 3 | accept | other×2 | 0 | {} |
| rev3: F5 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | other×1 | 0 | {} |
| rev3: F6 merge precedence | [] | 445 | 92 | accept | undecided×3 | 3 | {} |
| rev3: F7 back-edge from fold | [("review", 3)] | 29 | 4 | UndecidedBackEdgeInput | clean | 0 | {} |
| rev3: two outer rounds (F11 flag) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {("escalate", 2), ("implement", 3)} |

## 10. Revision 7 verification (phase 0.2g)

**Specification.** Plan revision 7 at `6a32c407`: §5.2 "Computed scope" (the **Alphabet-independent** and **Templates** bullets, and the non-member deepest-scope sentence), §7.1 **Order**, §7.2 rule 2, and the §16 S1–S5 table.

**Configuration.**
- `Config::default()` is the literal revision-7 reading. `Config::rev6()` is the previous default, so S1–S5 still reproduce under it. `rev5()`, `rev4()`, `rev3()` and the `_refined` presets are unchanged.
- The S-switches:
  - S1: `alternative_scopes`, which is `Agree` (rev6), `Deepest` (the 0.2e refinement) or `DeepestOnOneChain` (rev7);
  - S2: `template_inputs`, which is `Off` (rev6), `ScopeConsistency` (rev7's wording), `Frontier` (the 0.2e refinement) or `Pruned` (this run's proposal);
  - S3: `alphabet_independent`, new;
  - S4: `exit_gate_lifted`, unchanged;
  - S5: `satisfiability_first`, new. The 0.2e default already skipped such atoms, so `rev6()` now sets this `false` to reproduce S5 literally.
- `Config::rev7_refined()` is the default with `template_inputs = Pruned`.

**Added to the model.**
- **S3.** Lifting runs the §7.1 analysis a second time with every failure disposition possible (`checker::all_failures`). Each Summon keeps its resolved results and gets `execution_failed`, `input_conflicted`, and a `contract_failed` with no detail plus one per detail that some atom names. That set depends only on the authored surface. Satisfiability of an `again` atom (S5) still uses the derived alphabets. The survey takes 118 s, up from 96 s.
- **S1.** Under `DeepestOnOneChain`, the lifted scopes of all alternatives together must lie on one chain (`ScopesNotOnOneChain`).
- **S2.** Under `ScopeConsistency`, a template's inputs form an extra alternative that only scope consistency reads. Uniform lifting and exit inheritance still see only the site.

### 10.1 S1–S5 under revision 7

| # | Revision 7 (default) | `rev6()` |
|---|---|---|
| S1 | `report` gets scope `round`. Accepted and clean | `AlternativeScopesDisagree` only, and exploration is clean |
| S2 | **Not resolved.** Accepted, with `cross-visit-join: w in review#1` (T1) | Accepted, with the same witness |
| S3 | `seen` has scope `job` and ceiling 3, whether or not `post` can crash. Both are clean | It moves between `job` and the root |
| S4 | `three_level_exit(false)` is accepted and clean | `ExitNotGated` |
| S5 | §2.3 with `plan_revise = false` is accepted, with a §7.3 note | `UngatedAgain` |

Tests are in `tests/rev7_findings.rs`. The rev6 pins in `tests/rev6_findings.rs` now run under `Config::rev6()`.

### 10.2 Where revision 7's wording differs from the 0.2e refinements

1. **S1: stricter, and correct.** Revision 7 requires one nesting chain *across* alternatives. The 0.2e refinement dropped only the agreement check, so for alternatives in two sibling loops it picked one of the scopes arbitrarily. The case `sibling_loops_join("alts")` is now refused with `ScopesNotOnOneChain`, and its exploration shows four multi-admissions. In this case `NonExclusiveAlternatives` refuses it too. I found no case where the two alternatives are exclusive yet lie on two sibling chains.
2. **S2: a narrower rule, and a broader input set.** Revision 7 counts template inputs "for scope consistency" only. 0.2e proposed scope consistency *and* uniform lifting. Revision 7 also counts every input, so optional ones and skeleton ancestors of the site count too. 0.2e counted only the non-optional frontier. Both differences produce findings: T1 and T4 from the narrower rule, T2 from the broader set.
3. **S3: as proposed.** "Every failure disposition" is read as above. `cancelled` is not added, because it arises only through a fail-fast group, and the model already has it there.
4. **S4, S5: as proposed.**

### 10.3 Regressions

None. Every earlier specimen, mutation and §11 case, and every row of the survey's rev3–rev6 sections, gives the same verdict, the same states and the same terminals as §9.5. The one exception is S4's intended flip. No plan specimen is refused, and S3 rescopes none of them:
- §2.2 `report` stays at the root, with ceiling 1. It is unchanged with `check` crashing too.
- §2.3 `escalate` and `deliver` stay at the root, with ceiling 1. `review` keeps `prep`, and `split` keeps `implement`. This holds for the expansion, static-group and crashing-suite variants.

The N2 single-coordinator row (3,721 states, 296 held) and the R5 merged-coordinators row (1,345 states, 234 conflict terminals) are unchanged. Soundness against exploration holds for every accepted default row, except T1 and T4, which are documented.

### 10.4 New findings against revision 7

| # | Severity | Rule | One line |
|---|---|---|---|
| T1 | Moderate | §5.2 Templates | S2 is not resolved as worded. `report.out` lifts to the root, which encloses `w`'s scope `review`, so scope consistency passes. Only §5.4 rule 5 would refuse it, and revision 7 does not count template inputs there. |
| T2 | Minor (precision) | §5.2 Templates | Counting *every* template input refuses a template that reads an artifact local to an inner or earlier loop, although a Summon reads it through history. §2.3's `code_review` reading `plan.draft`, as `split` does, is refused with `ScopeInconsistent`. |
| T3 | Minor (precision, by design) | §5.2 Alphabet-independent | Conservative lifting can refuse, not only rescope. An outer `again` on a nested gate outcome is refused when a failure handler that cannot fire could continue the nested loop. |
| T4 | Moderate | §5.2 Templates; §4.1 | An optional template input crosses visits under every reading: rev6, rev7, and 0.2e. Templates have no alternative, so neither the decided-at-the-anchor check nor the timing flag runs on them. |

#### T1 (Moderate): S2 survives the fold

**Case:** `specimens::template_cross_visit` (S2's case), under the default.

**Result.** Accepted. Exploration shows `cross-visit-join: w in review#1 consumes root:report from review#2`, as in 0.2e.
- Scope consistency only asks that a lifted scope enclose the node's scope. A fact lifted *out* of the member's visit always passes that test.
- The defect is a join of a fact local to `review` (the site, via `log`) with a fact that lifted out of `review` (`report`). That is exactly §5.4 rule 5's uniform-lifting rule. 0.2e proposed "for scope consistency and uniform lifting", and the fold kept only the first half.

**Proposed.** Say "count as frontier facts for scope consistency and for §5.4 rule 5". `rev7_refined()` refuses the case with `UniformLiftingViolated`.

#### T2 (Minor, precision): ancestors of the site

**Cases.**
- §2.3 with `code_review` also reading `plan.draft` (`tests/rev7_findings.rs::t2_template_reading_an_inner_loop_artifact`).
- `specimens::nested_expansion(false)`: the site follows `inner`'s exit inside `outer`, and its template reads `inner.d`.

**Result.** Each is refused, with `ScopeInconsistent` on the template only. Exploration is clean.
- `plan.draft` settles on continuing `plan` visits, so it is local to `plan`, which does not enclose `implement`.
- For a Summon, the same input is a strict skeleton ancestor of the frontier and resolves through history (§5.4 rule 3). For a member it does the same, through the site's anchor.
- `split` reads `plan.draft` in the plan's own §2.3, so a template doing the same is a natural thing to write.

**Proposed.** Count the template's inputs minus those that are strict skeleton ancestors of another requirement (the site's collection included), as §5.3 does for a Summon's frontier. 0.2e's refinement did this, and accepts both cases cleanly.

#### T3 (Minor, precision, by design): conservative lifting can refuse

**Case:** `specimens::alphabet_lifting_nested`. S3's `job`, with `post` unable to fail, is nested in `outer`, whose `again` is `g: done`.

**Result.**
- Under `rev6()` it is accepted and explores clean. `done` never co-occurs with `job` continuing, so it lifts to `outer`, which is R4's pattern.
- Under revision 7, `post` is assumed to be able to fail. Then `recover` can continue `job` after `done`, and the case is refused: `AgainNamesNestedGate`, plus `ScopeInconsistent` on the entry's `again` frontier.

**Assessment.** This is the price S3 accepted, and no plan specimen pays it. It needs a handler for a failure that cannot occur, wired back into the loop. In practice every Runtime Summon can fail execution. The plan's "this is conservative" reads as if only scopes deepen. It could add "and can refuse an `again` or a member anchored on such a fact".

#### T4 (Moderate): optional template inputs

**Case:** `specimens::template_cross_visit_with(true)`. This is S2 with `report.out` read optionally.

**Result.** It is accepted under the default, under `rev6()`, and under the 0.2e `Frontier` setting.
- Exploration shows the cross-visit join, plus an unflagged timing-dependent input (`unflagged-varying {("w", 1)}`).
- The member reads `review#2`'s report or nothing, depending on timing.
- For a Summon, the same read is refused by the decided-at-the-anchor check (`optional from side branch`). A template has no alternative, so that check and the timing flag (§4.1) never run on it.

**Proposed.** Count optional template inputs too, minus ancestors, for scope consistency and rule 5. That is `TemplateInputs::Pruned`, which refuses the case with `UniformLiftingViolated`. Alternatively, run the §4.1 decidedness check on templates, with the site's anchor as their anchor.

**Combined wording for T1, T2 and T4.** "A template's inputs other than `expansion.item`, optional ones included, count as frontier facts for scope consistency and for §5.4 rule 5, except those that are skeleton ancestors of another requirement." Under that wording (`rev7_refined()`), every specimen keeps its verdict, both T2 cases are accepted cleanly, and T1 and T4 are refused.

**Hunted and found sound.**
- **An expansion inside a nested loop, and a Gather over it** (`nested_expansion(true)`). The site, template and Gather all have scope `inner`, and the Gather gates `inner`. `outer`'s gate `og` reads the Gather's population after `inner` exits, which resolves through `inner`'s exiting visit (rule 3). Accepted and clean under the default and `rev7_refined()`, at 169 states, with no cross-visit witness. A read from outside both loops was not tried.

### 10.5 Survey under revision 7

The legend is as in §8.5. "rev6:" rows use `Config::rev6()`. Rows marked with a T name a new finding.

| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying |
|---|---|---|---|---|---|---|---|
| repair | [] | 14 | 5 | accept | clean | 0 | {} |
| review-loop | [("review", 3)] | 41 | 7 | accept | clean | 0 | {} |
| feature (expansion, all suites fail) | [("prep", 1), ("plan", 2), ("implement", 2)] | 24079 | 5799 | accept | clean | 6 | {} |
| feature (two outer rounds) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| feature (static group) | [("prep", 1), ("plan", 2), ("implement", 2)] | 21784 | 5046 | accept | clean | 6 | {} |
| feature (crashes, pop≤3) | [("prep", 1), ("plan", 1), ("implement", 2)] | 233872 | 55762 | accept | clean | 6 | {} |
| feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} |
| reviewers | [] | 244 | 27 | accept | clean | 0 | {} |
| shards pop≤4 | [] | 13071 | 3157 | accept | clean | 0 | {} |
| votes pop≤4 | [] | 1569 | 121 | accept | clean | 0 | {} |
| fail-fast group | [] | 157 | 38 | accept | clean | 3 | {} |
| lead-in chain | [("review", 3)] | 26 | 6 | accept | clean | 0 | {} |
| two-branch lead-in | [("review", 3)] | 34 | 7 | accept | clean | 0 | {} |
| gated lead-in | [("review", 2)] | 20 | 4 | accept | clean | 0 | {} |
| stateless retry | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| retry + reuse + iteration | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} |
| 17 nested review loop | [("round", 2), ("review", 2)] | 77 | 21 | accept | clean | 0 | {} |
| 18 side branch | [("review", 3)] | 128 | 4 | accept | clean | 0 | {} |
| 19 side-branch join | [("review", 2)] | 67 | 3 | UniformLiftingViolated | other×1 | 0 | {} |
| 20 deep consumer | [("outer", 2), ("inner", 2)] | 81 | 21 | accept | clean | 0 | {} |
| 21 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | clean | 0 | {} |
| 23 back-edge from fold | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| 25 fold without when | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} |
| any over parallel | [] | 26 | 4 | NonExclusiveAlternatives | at-most-once×1; ceiling×1 | 0 | {} |
| optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| optional from side branch | [("review", 2)] | 66 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} |
| non-optional back-edge | [("review", 2)] | 2 | 1 | NonOptionalBackEdgeInput | clean | 0 | {} |
| split without when | [("prep", 1), ("plan", 1), ("implement", 2)] | 10491 | 290 | ExitNotExclusiveWithAgain,NonExclusiveAlternatives,ScopeInconsistent,UndecidedBackEdgeInput,UndecidedOptionalInput | at-most-once×2; ceiling×2; undecided×2; other×1; unflagged-varying {("escalate", 5), ("implement", 6)} | 6 | {} |
| review on implement.work | [("prep", 1), ("plan", 1), ("implement", 2)] | 2819 | 82 | ExitNotExclusiveWithAgain,ExitNotGated,ScopeInconsistent | at-most-once×2; ceiling×2; other×1 | 4 | {} |
| Mo3 retry exact reuse | [("job", 3)] | 7 | 2 | ExactReuseWithoutVaryingInput | clean | 0 | {} |
| again on inner exhaustion | [("outer", 2), ("inner", 2)] | 23 | 5 | accept | clean | 0 | {} |
| again on a direct member | [("outer", 2), ("inner", 2)] | 52 | 13 | accept | clean | 0 | {} |
| N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | clean | 0 | {} |
| N1 sibling join, two exits | [("la", 2), ("lb", 2)] | 475 | 9 | accept | clean | 0 | {} |
| N1 sibling join, two side branches | [("la", 2), ("lb", 2)] | 832 | 9 | ScopesNotOnOneChain,UniformLiftingViolated | at-most-once×2; ceiling×1 | 0 | {} |
| N1 sibling join, side branch + later exit | [("la", 2), ("lb", 2)] | 485 | 9 | UniformLiftingViolated | other×1 | 0 | {} |
| N2 single coordinator, one crash | [] | 3721 | 884 | accept | (held terminals 296) | 3 | {} |
| R5 merged coordinators' records | [] | 1345 | 272 | accept | (conflict terminals 234) | 3 | {} |
| N3 final join | [("review", 2)] | 29 | 3 | accept | clean | 0 | {} |
| N5 overlapping pair (rule 1) | [("la", 2), ("lb", 2)] | 590 | 73 | AgainNamesNestedGate,ScopeInconsistent | at-most-once×1; other×1 | 0 | {} |
| R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} |
| R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} |
| R3 per-visit member | [("review", 2), ("q", 2)] | 2830 | 37 | ExitNotExclusiveWithAgain,ScopeInconsistent | at-most-once×5; admitted-nondet×7; ceiling×2; other×1 | 0 | {} |
| R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | accept | clean | 0 | {} |
| back-edge input from a nested side branch | [("outer", 2), ("inner", 2)] | 590 | 27 | ExitNotExclusiveWithAgain,ExitNotGated,ScopeInconsistent,UndecidedBackEdgeInput | at-most-once×2; ceiling×2; undecided×2; other×1; unflagged-varying {("outer", 2)} | 1 | {} |
| S1 alternatives lift differently | [("round", 2), ("review", 2)] | 126 | 13 | accept | clean | 0 | {} |
| S1 alternatives on sibling chains | [("la", 2), ("lb", 2)] | 3433 | 9 | NonExclusiveAlternatives,ScopesNotOnOneChain | at-most-once×4; ceiling×3 | 0 | {} |
| S2 template input across visits (rev7 wording) | [("review", 2)] | 82 | 3 | accept | other×1 | 0 | {} |
| S2 (rev7_refined) | [("review", 2)] | 82 | 3 | UniformLiftingViolated | other×1 | 0 | {} |
| S3 post can fail (seen in job) | [("job", 3)] | 484 | 66 | accept | clean | 0 | {} |
| S3 post cannot fail (seen in job) | [("job", 3)] | 92 | 22 | accept | clean | 0 | {} |
| three-level exit, mid continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 8104 | 903 | accept | clean | 0 | {} |
| S4 three-level exit, outer continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 1650 | 351 | accept | clean | 0 | {} |
| S5 feature, plan never revises | [("prep", 1), ("plan", 1), ("implement", 2)] | 155 | 26 | accept | clean | 4 | {} |
| T2 code_review reads plan.draft | [("prep", 1), ("plan", 2), ("implement", 2)] | 433 | 63 | ScopeInconsistent | clean | 4 | {} |
| T2 (rev7_refined) | [("prep", 1), ("plan", 2), ("implement", 2)] | 433 | 63 | accept | clean | 4 | {} |
| T4 optional template input across visits | [("review", 2)] | 251 | 10 | accept | other×1; unflagged-varying {("w", 1)} | 1 | {} |
| T4 (rev7_refined) | [("review", 2)] | 251 | 10 | UniformLiftingViolated | other×1; unflagged-varying {("w", 1)} | 1 | {} |
| expansion inside a nested loop | [("outer", 2), ("inner", 2)] | 169 | 55 | accept | clean | 0 | {} |
| T2 expansion after a nested loop | [("outer", 2), ("inner", 2)] | 130 | 33 | ScopeInconsistent | clean | 0 | {} |
| T2 nested (rev7_refined) | [("outer", 2), ("inner", 2)] | 130 | 33 | accept | clean | 0 | {} |
| T3 again on a nested once fact, post cannot fail | [("outer", 2), ("job", 2)] | 521 | 37 | AgainNamesNestedGate,ScopeInconsistent | clean | 0 | {} |
| feature, revision-7 refinements | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| rev6: S1 alternatives disagree | [("round", 2), ("review", 2)] | 126 | 13 | AlternativeScopesDisagree | clean | 0 | {} |
| rev6: S1 (0.2e deepest) | [("round", 2), ("review", 2)] | 126 | 13 | accept | clean | 0 | {} |
| rev6: S2 template input across visits | [("review", 2)] | 82 | 3 | accept | other×1 | 0 | {} |
| rev6: S3 post can fail (seen in job) | [("job", 3)] | 484 | 66 | accept | clean | 0 | {} |
| rev6: S3 post cannot fail (seen at root) | [("job", 3)] | 92 | 22 | accept | clean | 0 | {} |
| rev6: S4 three-level exit, outer continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 1650 | 351 | ExitNotGated | clean | 0 | {} |
| rev6: S5 feature, plan never revises | [("prep", 1), ("plan", 1), ("implement", 2)] | 155 | 26 | UngatedAgain | clean | 4 | {} |
| rev6: T3 again on a nested once fact | [("outer", 2), ("job", 2)] | 521 | 37 | accept | clean | 0 | {} |
| rev6: feature, refinements (0.2e) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| rev5: N2 crash + divergent claims | [] | 11155 | 2984 | accept | (held terminals 968); (conflict terminals 2394) | 3 | {} |
| rev5: R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | at-most-once×1; ceiling×1 | 0 | {} |
| rev5: R1 nested exit (every loop) | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} |
| rev5: R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | at-most-once×2 | 0 | {} |
| rev5: R2 (records inherit) | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} |
| rev5: R3 per-visit member | [("review", 2), ("q", 2)] | 2830 | 37 | accept | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} |
| rev5: R3 (per-visit gated) | [("review", 2), ("q", 2)] | 2830 | 37 | PerVisitReachesContinuation | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} |
| rev5: R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | AgainNamesNestedGate | clean | 0 | {} |
| rev5: feature, refinements (rev5_refined) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} |
| rev4: N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev4: N2 crash (AfterStopOnly) | [] | 4081 | 962 | accept | final-records×3; (held terminals 296) | 3 | {} |
| rev4: N2 crash (Unconditional) | [] | 1299 | 348 | accept | admitted-nondet×8; final-records×9 | 3 | {} |
| rev4: N3 final join | [("review", 2)] | 29 | 3 | SingleAttachmentViolated | clean | 0 | {} |
| rev4: N5 overlapping pair, nested | [("la", 2), ("lb", 2)] | 590 | 73 | accept | at-most-once×1; other×1 | 0 | {} |
| rev3: F2 side branch | [("review", 3)] | 128 | 4 | accept | at-most-once×2; ceiling×2 | 0 | {} |
| rev3: F3 side-branch join | [("review", 2)] | 57 | 3 | accept | at-most-once×1; ceiling×1; other×2 | 0 | {} |
| rev3: F3 join (rule 0, no check) | [("review", 2)] | 61 | 3 | accept | other×2 | 0 | {} |
| rev3: F5 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | other×1 | 0 | {} |
| rev3: F6 merge precedence | [] | 445 | 92 | accept | undecided×3 | 3 | {} |
| rev3: F7 back-edge from fold | [("review", 3)] | 29 | 4 | UndecidedBackEdgeInput | clean | 0 | {} |
| rev3: two outer rounds (F11 flag) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {("escalate", 2), ("implement", 3)} |

### 10.6 Convergence across all runs

| Run | Revision verified | Findings | Major | Moderate | Minor | Editorial | Tests at end |
|---|---|---|---|---|---|---|---|
| 0.1 | 3 | F1–F11: 11 | 3 | 3 | 5 | 0 | — |
| 0.2a | 4 | N1–N6: 6 | 1 | 2 | 2 | 1 | — |
| 0.2c | 5 | R1–R6: 6 | 1 | 3 | 1 | 1 | — |
| 0.2e | 6 | S1–S5: 5 | 0 | 1 | 3 | 1 | 103 |
| 0.2g | 7 | T1–T4: 4 | 0 | 2 | 2 | 0 | 116 |

**Reading the trend.**
- There has been no Major finding for two rounds.
- The Moderates have narrowed to one rule, the §5.2 template sentence.
  - T1 is a fold omission: half of S2's proposed wording was dropped.
  - T4 is a gap that S2's own refinement shared.
- Everything else in revision 7 was verified as proposed or stricter.
- The template sentence, rewritten as in §10.4, is the one remaining edit. I expect it to close without new rules. Its replacement is already executable as `rev7_refined()`, and it changes no specimen.

**Still not modelled.** None of these was reached by any run's findings:
- ambiguous Wakings, and the `held` live-frontier class outside quiescence;
- `attempt` and `value` atoms;
- Waking retries;
- Publish;
- deriving result alphabets. Alphabets are declared per specimen. Since S3, scope no longer depends on them, but exclusivity and decidedness still do;
- §7.3 satisfiability itself. The model only routes unsatisfiable `again` atoms away from rule 1 (S5);
- the Expansion/Gather runtime beyond the §4.9 contract, and population sizes above 4.

**Run.** 116 tests in 3 min 9 s of wall time, including the build. The survey alone takes 118 s. Peak RSS is about 650 MB, and the target directory is 909 MB.

## 11. Revision 8 verification (phase 0.5)

**Specification.** Plan revision 8 at `b5b06769`: §5.4 (the walk), §4.4 (previous-visit inputs of any member, their classification, members), §2.5 (the coding agent), §4.8 (dispatch, fenced cancellation), §5.5 (resume under a new continuation, scope-continuation keys), §5.2 Templates (inputs from site ancestors only), and §11 cases 26–29.

**Configuration.**
- `Config::default()` is the revision-8 reading:
  - `resolution = Walk`;
  - `walk_first = Maximal`;
  - `prev_visit = Members`;
  - `launch = Dispatch`;
  - `continuation_keys = Scope`;
  - `recovery = FencedDispatched`;
  - `template_inputs = Ancestors`;
  - `unsafe_fail_fast_refused`.
- `Config::rev7()` is the previous default, unchanged. `rev7_refined()` is now based on it. Every revision-7 pin in `tests/rev7_findings.rs` runs under `rev7()`.
- `Config::rev8_literal()` is the default with the per-path uniqueness check (`PerPath`, U2) and the literal recovery (`Fenced`, U4).
- `Config::rev8_refined()` is the default with this run's two proposals:
  - `walk_previous_bound` (U1);
  - `MembersOptional`, under which non-optional inputs are never previous-visit candidates (U3).

**Added to the model.**
- **The walk (§5.4), implemented literally as resolution.**
  - Predecessors are an Activation's admission anchors, its resolved inputs and its resolved state slots, plus a cohort's members.
  - The walk is bounded by the reader's enclosing visit: a hit's scope path must agree with the reader's path minus its last element.
  - Under `Walk`, every admission, template input and `previous` state selection is resolved by the walk.
  - The revision-7 case rules remain as `Cases`. Their previous-visit lookup is generalized to non-entry readers: it descends from visit n−1's boundary facts, the exiting-visit rule of F5.
- **Shadow comparison.** `explore_shadow` re-resolves every admission and every template input under the other rule in every explored state, and records each difference. The survey's `walk≠cases` column counts differences against comparisons.
- **Previous-visit classification (§4.4), as an exact fixpoint.**
  - The candidates are the input edges that close a cycle once `again` and `previous` edges are removed.
  - One application keeps a candidate when its reader and producer are members of a common loop, with membership computed under the candidate set, and the producer is reachable from the reader in the skeleton without that edge.
  - Every subset is tested, up to 16 candidates. No fixpoint gives `PreviousVisitUnclassified`. Several give `AmbiguousPreviousVisit`.
  - Membership counts a member's previous-visit producer as a back-edge dependency of the loop, as §4.4's list says ("inputs, of *any* member"). This is iterated with membership.
  - `prev_visit_iteration` is the naive simultaneous iteration, kept to show U3.
- **Dispatch (`Env::dispatch`).** Launch is dispatch (`Ev::Launch`), and the worker records its Waking later (`Ev::Waking`).
  - Under `LaunchPoint::Dispatch` the launch claim is taken at dispatch. A worker that finds a `GroupStop` writes a pre-launch `cancelled`.
  - `LaunchPoint::WorkerWaking` is revision 7 as the code landed: the claim is registered at the Waking, outside the coordinator.
- **Recovery.**
  - `Fenced` is the literal §4.8 text: a dispatched member with no Waking is claimed `cancelled` through the launch-or-cancel key.
  - `FencedDispatched` closes such a member `cancelled` by fencing its dispatch, and closes a launched member `cancelled { started: true }`.
  - With no stop pending, both replay the member under the landed rules. The late-runner-report and lose paths are gone.
- **Continuation keys.**
  - `FactKey` carries the continuation, and every crash mints a new one.
  - Under `Scope`, keys are scope-continuation keys, the same across resume.
  - A second record of the same occurrence under another continuation is `duplicate-record`. A launch after the member's recorded stop is `launch-after-stop`.
  - `Env::crash_anywhere` lets the crash fire at any point with work pending, not only while a fail-fast member runs.
- **Mo6.** `TemplateInputNotAncestor` is raised for a template input whose producer is neither the site nor a site ancestor, unless it can never be admitted.
- **`UnsafeFailFastMember`.** It is raised for a fail-fast member declaring `unsafe` retry.

### 11.1 The walk against the revision-7 case rules

| Configuration | Specimens and cases with a difference | Comparisons |
|---|---|---|
| default (`Maximal`) | §2.3 at the plan's budgets (`escalate`, 7–16 per row), §2.3 at budgets 3 (`implement#3`, 20), `conditional_previous` (1), and refused rows only (19, R3, U5, Mo6, U3, U2) | 74 differences in 5,278,091 comparisons over every shadowed survey row, refined rows included |
| `rev8_refined()` | none: every accepted specimen and case agrees, in every explored state | 0 differences in each refined row, for example 89,892 comparisons at budgets 3 and 771,579 over two outer rounds |

- **Equal.** On §2.2, §2.5 (standalone and nested), every lead-in, the reviewers, shards and votes, the fail-fast group, cases 17–25, N1–N5, R1–R4, S1–S5, T2 and every nested-loop case, the two rules agree in every explored state.
- **Different (U1).** Under the default the walk reaches past visit n−1 when visit n−1 did not produce P. The case rules give nothing there. The plan's intent is the case rules (U1).
- **Different (refused rows).** Rows the checker refuses differ, for example the F3 side join, U5 and Mo6. The checker refuses each of them on other grounds, and none is a plan specimen.

### 11.2 New findings against revision 8

| # | Severity | Rule | One line |
|---|---|---|---|
| U1 | Moderate | §5.4 walk; §4.4 | The walk reaches an *older* visit when visit n−1 did not produce P. That contradicts §4.4's "visit n−1" and §2.3's "absent when the previous visit did not produce it". |
| U2 | Major | §5.4 Unique | Read literally, "every path finds the same Activation" fails on §2.2's `decide#2`, so §2.2 never reaches its second decision. |
| U3 | Moderate | §4.4 classification | "Iterated to a fixpoint" is not an algorithm. The naive iteration oscillates on every plan loop. The fixpoint equation has two solutions for natural shapes, including §2.5 with a reviewer that reads the attempt's context. |
| U4 | Major | §4.8 recovery | Read literally, recovery's cancel claim loses to the launch claim taken at dispatch, so a dispatched member with no Waking is never closed. That is M1's symptom again. |
| U5 | Minor (rationale) | §4.1, §5.2 Templates | Under the walk, optional reads of a running member or side branch, and Mo6's non-ancestor template inputs, are deterministic. The refusals stand, but "its presence would depend on timing" is no longer why. |

#### U1 (Moderate): the walk reaches past the previous visit

**Case:** `specimens::conditional_previous()`, budgets `e = 3`.
- `p` runs only when `g` passes, and `e` reads `p.out` as a previous-visit input.
- Visit 1 passes and `q` asks for changes. Visit 2 fails `g`.

**Result.**
- The case rules give `e#3` nothing.
- The walk goes from `e#3` back through `q#2` and `e#2`, finds no `p` in visit 2, and keeps walking into visit 1, where it finds `p#1`. Exploration reports it stale (`e#3:e received e#1:p`).
- In §2.3 at the plan's budgets, `escalate` ("all from the final implementation visit") receives the previous visit's `code_review_results` population after a failing test visit (`tests/rev8_findings.rs::u1_escalate_receives_an_earlier_review_population`). At budgets 3, `implement#3` receives `implement#1`'s review.

**Which side is right.** The case rules. §4.4 says "visit n−1 … absent on visit 1". §2.3's comments say "absent when the previous visit did not produce it". §3.1 describes the read as "the previous attempt's". The walk as written has no notion of "the previous visit". It stops only at the reader's enclosing visit.

**Proposed.** "A hit inside a loop that also contains the reader counts only when it lies in the newest visit of that loop the walk has entered, or at visit n−1 of a common loop. Otherwise that path finds nothing." This is `walk_previous_bound`. Under it the walk equals the case rules on every accepted specimen (§11.1).

#### U2 (Major): "every path finds the same" blocks §2.2

**Case:** §2.2 (`review_loop(false)`) under `rev8_literal()`, budget 2.

**Result.**
- `decide#2` reads `summarize.summary`.
- The path through its anchor finds `summarize#2`.
- The path `check#2 ← review#2 ← fold#1 ← decide#1` finds `summarize#1`, because every predecessor path is walked and `summarize#1` is first on that one.
- The read is not unique, so `decide#2` is never admitted (`walk-nonunique: summarize has 2 first hits`). The same happens in §2.3.

**Which side is right.** The plan's samples. §2.2 obviously means the current visit's `summarize`.

**Proposed.** "The first Activation of P is the one no other Activation of P found by the walk follows causally (the most recent)." That is `WalkFirst::Maximal`, the default. With it, the uniqueness question reduces to the case rules' exclusivity, and no specimen gains a refusal.

#### U3 (Moderate): the previous-visit classification

**Results.**
- **Naive iteration does not terminate.** Applying the test to all candidates at once, starting from none, alternates between "every cycle edge" and "none". This happens on §2.5, nested §2.5 and §2.3 (`prev_visit_iteration`). With no previous-visit inputs, nothing is a member, so every cycle edge qualifies; with all of them, the skeleton loses the edges that made `P` reachable.
- **The fixpoint equation is unique on every plan specimen.** That covers §2.2, §2.3 (every variant), §2.5 standalone and nested, and every §11 case. Reachability must be taken in the skeleton, not in the full graph.
- **Two members reading each other** (`mutual_readers`) has two fixpoints, one for each direction. Nothing in §4.4 picks one. The model refuses it as `AmbiguousPreviousVisit` under every configuration.
- **A member reading a producer in a nested loop downstream** (`nested_downstream_reader`) also has two fixpoints. The second classifies the inner entry's non-optional read of `m.out` as previous-visit, which rotates `m` into the inner loop. It is then refused as overlapping.
- **§2.5 with `review` also reading `attempt.context`** (`coding_agent_review_context`) has two fixpoints. The intended one is that `code` reads the previous `review.notes`. The second is that `review` reads the previous `code.work` and `code` the current `review.notes`. It is a fixpoint because §4.4 makes a member's previous-visit producer a back-edge dependency, so `code` stays a member. This is a natural way to write §2.5.
- **Located refusal.** The plan's own located-message example, `audit` reading `code.work` with `code` reading `audit.report`, is classified previous-visit (`audit` becomes a member through that dependency). It is refused with `UndecidedBackEdgeInput`, as §4.4 says.

**Proposed.**
- Replace "iterated to a fixpoint" with: "a non-optional input is never a previous-visit input; it is a requirement and orders the visit. Among optional inputs, the classification is the unique solution of the equation; if there is none, or more than one, the Ritual is refused, naming the inputs."
- Under that rule (`MembersOptional`, in `rev8_refined()`), §2.5 with the reviewer's context read and the nested downstream reader each have one fixpoint and are accepted and clean. Mutual readers stay refused, and the plan specimens are unchanged.
- The implementation needs a solver, not an iteration. Enumerating subsets is exact for the at most 16 candidates seen here. A practical one is the greatest fixpoint from "all optional cycle edges", followed by a uniqueness check.

#### U4 (Major-leaning): literal fenced recovery strands a dispatched member

**Case:** `fail_fast_group` with `Env::crash_dispatch()` under `rev8_literal()`.

**Result.**
- The coordinator crashes after `GroupStop` while a member is dispatched but has no Waking.
- On resume, §4.8 "claims `cancelled` through the launch-or-cancel key". But under revision 8 the launch claim is taken at dispatch, so the key is already won.
- The worker died with the coordinator, so nothing writes the member's final record. The group result waits forever (`not_quiescent`, `orphans`).
- The survey row shows `admitted-nondet×3` and 126 conflict terminals as well.

**Proposed.** "Recovery fences a dispatched member's lease and closes it `cancelled { started: false }`. The launch claim at dispatch does not prevent this, because the fence makes the dispatch's later Waking impossible." That is `FencedDispatched`, the default. Under it, case 28 always terminates without an operator (§11.3).

#### U5 (Minor, rationale): optional reads are deterministic under the walk

**Cases.** "optional from running member", "optional from side branch", S2 and T4 under the default.

**Result.**
- Each is still refused, as `UndecidedOptionalInput` or `TemplateInputNotAncestor`.
- Exploration is clean with no varying input. The walk resolves only through causal predecessors, so a producer that is not an ancestor resolves to the newest causal one, possibly the previous visit's, or to nothing, deterministically.
- Under `rev7()` the same reads vary with timing, and S2/T4 still show `cross-visit-join`.

**Assessment.** Keep the refusals: the value read is surprising, often the previous visit's `lint`. But §4.1's and §5.2's justification, "would depend on timing", should read "would resolve to an earlier visit's fact or nothing, whatever this visit does".

### 11.3 §11 cases 26–29 and Mo6

| Case | Result (default) | Comparison |
|---|---|---|
| 26 coding agent | Holds. `code#n` gets `code#(n−1).work` and `review#(n−1).notes`, and nothing on attempt 1. `review#n` gets `code#n`. Clean at 24 states. | — |
| 26 nested, `prep.state.work` | Holds. Attempt 1 of every outer round gets nothing from the last round, and `prep.state.work` carries the work. Clean at 81 states. | — |
| 27 stop between dispatch and Waking | Holds. The worker sees the stop and records no Waking, and the final record is `cancelled`. Every atomic-launch final is reachable. The extra finals cancel members that were already running. 1,061 states. | `rev7()` under `WorkerWaking` (M2): `launch-after-stop`, `final-records×3`, 126 conflict terminals |
| 28 crash while stopping | Fenced, with 0 held terminals, every terminal recording the group result, and quiescent. 2,325 states, 102 fenced terminals. | `rev7()`: 296 held terminals. `rev8_literal()`: stuck (U4) |
| 28 `unsafe` fail-fast member | `UnsafeFailFastMember` | accepted under `rev7()` |
| 29 resume keys | Under scope keys, resume after an `AdmissionDecision` re-admits nothing, and a crash at any point is clean (`repair`, 28 states; `fail_fast_pair` with dispatch, 194 states). Resume after `GroupStop` finds the stop and only cancels. | Plain continuation keys: `repair` gives at-most-once×6 and admitted-nondet×7. On `fail_fast_pair`, resume writes a second `GroupStop` for the same occurrence and re-admits the group |
| Mo6 | S2 and T4 are refused with `TemplateInputNotAncestor`. T2's `plan.draft` and an exited nested loop are accepted and clean. | Under `rev7()` with the rule, the same refusals and the `cross-visit-join` witness |

The survey's crash rows were re-run under the new recovery:
- "N2 single coordinator, one crash" is now fenced: 1,133 states, 78 fenced terminals, no held terminal. Revision 7 had 3,721 states and 296 held.
- "feature crashes, crash + dispatch" gives 74,612 states and 4,235 fenced terminals, and is clean.

### 11.4 Regressions and soundness

- **Earlier findings.**
  - F1–F11, N1–N5, R1–R5, S1–S5 and T1–T4 reproduce under their presets.
  - Two pins flip under the walk and now run under `rev7()`: F5, whose previous-visit lookup is now the exiting-visit descent, and F8, whose setting is inert under the walk.
  - F11 runs under `rev8_refined()`.
- **Mutations.** All 16 still refused.
  - The guardrail on optional-from-running is now spurious under the walk (U5). The tests assert that `rev7()` exhibits the defect.
  - "split without when" also gains `AmbiguousPreviousVisit`.
  - The three revision-3 membership pins run on `rev7()`, with entry-only previous-visit inputs.
- **Plan specimens.** No plan specimen is refused under the default or under `rev8_refined()`.
- **Soundness against exploration.** It holds for every accepted default row, except the documented U1 rows (stale×1).
- **Rows that changed.** "R3 per-visit member" (2,830 to 1,030 states) and "split without when" (10,491 to 125) explore less, because the new membership changes the loops. Both stay refused with their earlier codes.

### 11.5 Survey under revision 8

The legend is as in §8.5. `walk≠cases` is "differences of comparisons" from the shadow run, and "—" means not compared. "rev7:" rows use `Config::rev7()`.

| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying | walk≠cases |
|---|---|---|---|---|---|---|---|---|
| repair | [] | 14 | 5 | accept | clean | 0 | {} | 0 of 73 |
| review-loop | [("review", 3)] | 41 | 7 | accept | clean | 0 | {} | 0 of 410 |
| feature (expansion, all suites fail) | [("prep", 1), ("plan", 2), ("implement", 2)] | 24079 | 5799 | accept | clean | 6 | {} | 7 of 272960 |
| feature (two outer rounds) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} | 16 of 771579 |
| feature (static group) | [("prep", 1), ("plan", 2), ("implement", 2)] | 21784 | 5046 | accept | clean | 6 | {} | 7 of 230026 |
| feature (crashes, pop≤3) | [("prep", 1), ("plan", 1), ("implement", 2)] | 233872 | 55762 | accept | clean | 6 | {} | 8 of 1819689 |
| U1 feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | stale×1 | 4 | {} | 20 of 89892 |
| feature (budgets 3, rev8_refined) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} | 0 of 89892 |
| reviewers | [] | 244 | 27 | accept | clean | 0 | {} | 0 of 598 |
| shards pop≤4 | [] | 13071 | 3157 | accept | clean | 0 | {} | 0 of 23358 |
| votes pop≤4 | [] | 1569 | 121 | accept | clean | 0 | {} | 0 of 1720 |
| fail-fast group | [] | 157 | 38 | accept | clean | 3 | {} | 0 of 474 |
| lead-in chain | [("review", 3)] | 26 | 6 | accept | clean | 0 | {} | 0 of 235 |
| two-branch lead-in | [("review", 3)] | 34 | 7 | accept | clean | 0 | {} | 0 of 238 |
| gated lead-in | [("review", 2)] | 20 | 4 | accept | clean | 0 | {} | 0 of 113 |
| stateless retry | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} | 0 of 103 |
| retry + reuse + iteration | [("job", 3)] | 13 | 4 | accept | clean | 0 | {} | 0 of 103 |
| 17 nested review loop | [("round", 2), ("review", 2)] | 77 | 21 | accept | clean | 0 | {} | 0 of 1948 |
| 18 side branch | [("review", 3)] | 128 | 4 | accept | clean | 0 | {} | 0 of 1213 |
| 19 side-branch join | [("review", 2)] | 67 | 3 | UniformLiftingViolated | stale×1; other×2 | 0 | {} | 1 of 535 |
| 20 deep consumer | [("outer", 2), ("inner", 2)] | 81 | 21 | accept | clean | 0 | {} | 0 of 1425 |
| 21 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | clean | 0 | {} | 0 of 1302 |
| 23 back-edge from fold | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} | 0 of 309 |
| 25 fold without when | [("review", 3)] | 29 | 4 | accept | clean | 0 | {} | 0 of 309 |
| any over parallel | [] | 26 | 4 | NonExclusiveAlternatives | at-most-once×1; ceiling×1 | 0 | {} | 0 of 59 |
| U5 optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | clean | 0 | {} | 3 of 227 |
| U5 optional from side branch | [("review", 2)] | 66 | 6 | UndecidedOptionalInput | clean | 0 | {} | 2 of 361 |
| non-optional back-edge | [("review", 2)] | 2 | 1 | NonOptionalBackEdgeInput | clean | 0 | {} | 0 of 4 |
| split without when | [("prep", 1), ("plan", 1), ("implement", 2)] | 125 | 21 | AmbiguousPreviousVisit,BackEdgeOnNonMember,ExitNotExclusiveWithAgain,ExitNotGated,NonExclusiveAlternatives,NonOptionalBackEdgeInput,ScopeInconsistent,TemplateInputNotAncestor,UndecidedBackEdgeInput,UndecidedOptionalInput,UngatedAgain | clean | 4 | {} | 0 of 1583 |
| review on implement.work | [("prep", 1), ("plan", 1), ("implement", 2)] | 2819 | 82 | ExitNotExclusiveWithAgain,ExitNotGated,ScopeInconsistent | at-most-once×2; ceiling×2; other×1 | 4 | {} | 0 of 28625 |
| Mo3 retry exact reuse | [("job", 3)] | 7 | 2 | ExactReuseWithoutVaryingInput | clean | 0 | {} | 0 of 41 |
| again on inner exhaustion | [("outer", 2), ("inner", 2)] | 23 | 5 | accept | clean | 0 | {} | 0 of 304 |
| again on a direct member | [("outer", 2), ("inner", 2)] | 52 | 13 | accept | clean | 0 | {} | 0 of 1314 |
| N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | clean | 0 | {} | 0 of 1782 |
| N1 sibling join, two exits | [("la", 2), ("lb", 2)] | 475 | 9 | accept | clean | 0 | {} | 0 of 5575 |
| N1 sibling join, two side branches | [("la", 2), ("lb", 2)] | 832 | 9 | ScopesNotOnOneChain,UniformLiftingViolated | at-most-once×2; ceiling×1 | 0 | {} | 0 of 14395 |
| N1 sibling join, side branch + later exit | [("la", 2), ("lb", 2)] | 485 | 9 | UniformLiftingViolated | other×1 | 0 | {} | 0 of 6356 |
| N2 single coordinator, one crash (fenced) | [] | 1133 | 262 | accept | (fenced terminals 78) | 3 | {} | 0 of 2690 |
| R5 merged coordinators' records | [] | 1345 | 272 | accept | (conflict terminals 234) | 3 | {} | 0 of 3534 |
| N3 final join | [("review", 2)] | 29 | 3 | accept | clean | 0 | {} | 0 of 352 |
| N5 overlapping pair (rule 1) | [("la", 2), ("lb", 2)] | 590 | 73 | AgainNamesNestedGate,ScopeInconsistent | at-most-once×1; other×1 | 0 | {} | 0 of 4510 |
| R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} | 0 of 1721 |
| R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} | 0 of 71709 |
| R3 per-visit member | [("review", 2), ("q", 2)] | 1030 | 21 | ExitNotExclusiveWithAgain,ScopeInconsistent | at-most-once×3; admitted-nondet×7; ceiling×2; other×1 | 0 | {} | 2 of 15867 |
| R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | accept | clean | 0 | {} | 0 of 960 |
| back-edge input from a nested side branch | [("outer", 2), ("inner", 2)] | 590 | 27 | ExitNotExclusiveWithAgain,ExitNotGated,ScopeInconsistent,UndecidedBackEdgeInput | at-most-once×2; ceiling×2 | 0 | {} | 1 of 6217 |
| S1 alternatives lift differently | [("round", 2), ("review", 2)] | 126 | 13 | accept | clean | 0 | {} | 0 of 2260 |
| S1 alternatives on sibling chains | [("la", 2), ("lb", 2)] | 3433 | 9 | NonExclusiveAlternatives,ScopesNotOnOneChain | at-most-once×4; ceiling×3 | 0 | {} | 0 of 74064 |
| S2 template input across visits (Mo6 refused) | [("review", 2)] | 56 | 3 | TemplateInputNotAncestor | clean | 0 | {} | 2 of 783 |
| S2 (rev7_refined) | [("review", 2)] | 82 | 3 | UniformLiftingViolated | other×1 | 0 | {} | — |
| S3 post can fail (seen in job) | [("job", 3)] | 484 | 66 | accept | clean | 0 | {} | 0 of 12707 |
| S3 post cannot fail (seen in job) | [("job", 3)] | 92 | 22 | accept | clean | 0 | {} | 0 of 2403 |
| three-level exit, mid continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 8104 | 903 | accept | clean | 0 | {} | 0 of 457304 |
| S4 three-level exit, outer continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 1650 | 351 | accept | clean | 0 | {} | 0 of 99489 |
| S5 feature, plan never revises | [("prep", 1), ("plan", 1), ("implement", 2)] | 155 | 26 | accept | clean | 4 | {} | 0 of 819 |
| T2 code_review reads plan.draft | [("prep", 1), ("plan", 2), ("implement", 2)] | 433 | 63 | accept | clean | 4 | {} | 0 of 4217 |
| T2 (rev7_refined) | [("prep", 1), ("plan", 2), ("implement", 2)] | 433 | 63 | accept | clean | 4 | {} | — |
| T4 optional template input across visits (Mo6 refused) | [("review", 2)] | 251 | 10 | TemplateInputNotAncestor | clean | 0 | {} | 2 of 2741 |
| T4 (rev7_refined) | [("review", 2)] | 251 | 10 | UniformLiftingViolated | other×1; unflagged-varying {("w", 1)} | 1 | {} | — |
| expansion inside a nested loop | [("outer", 2), ("inner", 2)] | 169 | 55 | accept | clean | 0 | {} | 0 of 4315 |
| T2 expansion after a nested loop | [("outer", 2), ("inner", 2)] | 130 | 33 | accept | clean | 0 | {} | 0 of 4241 |
| T2 nested (rev7_refined) | [("outer", 2), ("inner", 2)] | 130 | 33 | accept | clean | 0 | {} | — |
| T3 again on a nested once fact, post cannot fail | [("outer", 2), ("job", 2)] | 521 | 37 | AgainNamesNestedGate,ScopeInconsistent | clean | 0 | {} | 0 of 14401 |
| feature, revision-7 refinements | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} | — |
| 26 coding agent (§2.5) | [("attempt", 3)] | 24 | 5 | accept | clean | 0 | {} | 0 of 215 |
| 26 coding agent nested, prep.state.work | [("prep", 2), ("attempt", 2)] | 81 | 21 | accept | clean | 0 | {} | 0 of 1609 |
| U3 §2.5 review also reads attempt.context | [("attempt", 3)] | 7 | 2 | AmbiguousPreviousVisit,NonOptionalBackEdgeInput,UndecidedBackEdgeInput,UndecidedOptionalInput,UniformLiftingViolated | clean | 0 | {} | 0 of 22 |
| U3 §2.5 review reads attempt.context (rev8_refined) | [("attempt", 3)] | 24 | 5 | accept | clean | 0 | {} | 0 of 215 |
| U3 mutual readers | [("e", 2)] | 5 | 1 | AmbiguousPreviousVisit,UndecidedOptionalInput | clean | 0 | {} | 1 of 11 |
| U3 nested downstream reader | [("oe", 2), ("ie", 2)] | 3 | 1 | AmbiguousPreviousVisit,OverlappingLoops | clean | 0 | {} | 0 of 20 |
| U3 nested downstream reader (rev8_refined) | [("oe", 2), ("ie", 2)] | 77 | 21 | accept | clean | 0 | {} | 0 of 1429 |
| U1 conditional previous producer | [("e", 3)] | 72 | 15 | accept | stale×1 | 0 | {} | 1 of 1497 |
| U1 conditional previous (rev8_refined) | [("e", 3)] | 72 | 15 | accept | clean | 0 | {} | 0 of 1497 |
| U2 review loop, per-path walk (rev8_literal) | [("review", 3)] | 23 | 4 | accept | other×1 | 0 | {} | 1 of 99 |
| 27 stop between dispatch and Waking | [] | 1061 | 170 | accept | clean | 3 | {} | 0 of 1710 |
| 28 crash while stopping, dispatch (fenced) | [] | 2325 | 442 | accept | (fenced terminals 102) | 3 | {} | 0 of 4958 |
| U4 crash while stopping, dispatch (rev8_literal) | [] | 2451 | 568 | accept | admitted-nondet×3; (conflict terminals 126); (fenced terminals 126) | 3 | {} | 0 of 4421 |
| 28 unsafe fail-fast member | [] | 157 | 38 | UnsafeFailFastMember | clean | 3 | {} | 0 of 474 |
| 29 fail-fast pair, crash anywhere + dispatch | [] | 194 | 36 | accept | (fenced terminals 4) | 2 | {} | 0 of 297 |
| 29 repair, crash anywhere, scope keys | [] | 28 | 10 | accept | clean | 0 | {} | 0 of 111 |
| feature crashes, crash + dispatch (fenced) | [("prep", 1), ("plan", 1), ("implement", 2)] | 74612 | 11557 | accept | (fenced terminals 4235) | 6 | {} | 0 of 331493 |
| feature, revision-8 refinements | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} | 0 of 771579 |
| rev7: feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} | — |
| rev7: optional from running member | [("review", 2)] | 47 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} | — |
| rev7: optional from side branch | [("review", 2)] | 66 | 6 | UndecidedOptionalInput | undecided×2; unflagged-varying {("report", 2)} | 1 | {} | — |
| rev7: N2 single coordinator, one crash (held) | [] | 3721 | 884 | accept | (held terminals 296) | 3 | {} | — |
| rev7: M2 worker launches after the stop | [] | 2279 | 398 | accept | final-records×3; (conflict terminals 126) | 3 | {} | — |
| rev7: Mo5 repair, crash anywhere, plain keys | [] | 1994 | 170 | accept | at-most-once×6; admitted-nondet×7; ceiling×6; other×1 | 0 | {} | — |
| rev7: S2 template input across visits | [("review", 2)] | 82 | 3 | accept | other×1 | 0 | {} | — |
| rev7: T2 code_review reads plan.draft | [("prep", 1), ("plan", 2), ("implement", 2)] | 433 | 63 | ScopeInconsistent | clean | 4 | {} | — |
| rev7: T4 optional template input across visits | [("review", 2)] | 251 | 10 | accept | other×1; unflagged-varying {("w", 1)} | 1 | {} | — |
| rev7: T2 expansion after a nested loop | [("outer", 2), ("inner", 2)] | 130 | 33 | ScopeInconsistent | clean | 0 | {} | — |
| rev6: S1 alternatives disagree | [("round", 2), ("review", 2)] | 126 | 13 | AlternativeScopesDisagree | clean | 0 | {} | — |
| rev6: S1 (0.2e deepest) | [("round", 2), ("review", 2)] | 126 | 13 | accept | clean | 0 | {} | — |
| rev6: S2 template input across visits | [("review", 2)] | 82 | 3 | accept | other×1 | 0 | {} | — |
| rev6: S3 post can fail (seen in job) | [("job", 3)] | 484 | 66 | accept | clean | 0 | {} | — |
| rev6: S3 post cannot fail (seen at root) | [("job", 3)] | 92 | 22 | accept | clean | 0 | {} | — |
| rev6: S4 three-level exit, outer continues | [("outer", 2), ("mid", 2), ("inner", 2)] | 1650 | 351 | ExitNotGated | clean | 0 | {} | — |
| rev6: S5 feature, plan never revises | [("prep", 1), ("plan", 1), ("implement", 2)] | 155 | 26 | UngatedAgain | clean | 4 | {} | — |
| rev6: T3 again on a nested once fact | [("outer", 2), ("job", 2)] | 521 | 37 | accept | clean | 0 | {} | — |
| rev6: feature, refinements (0.2e) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} | — |
| rev5: N2 crash + divergent claims | [] | 11155 | 2984 | accept | (held terminals 968); (conflict terminals 2394) | 3 | {} | — |
| rev5: R1 nested exit | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | at-most-once×1; ceiling×1 | 0 | {} | — |
| rev5: R1 nested exit (every loop) | [("outer", 2), ("inner", 2)] | 111 | 21 | accept | clean | 0 | {} | — |
| rev5: R2 per-visit cohorts | [("review", 2)] | 3782 | 3 | accept | at-most-once×2 | 0 | {} | — |
| rev5: R2 (records inherit) | [("review", 2)] | 3782 | 3 | accept | clean | 0 | {} | — |
| rev5: R3 per-visit member | [("review", 2), ("q", 2)] | 2830 | 37 | accept | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} | — |
| rev5: R3 (per-visit gated) | [("review", 2), ("q", 2)] | 2830 | 37 | PerVisitReachesContinuation | at-most-once×1; admitted-nondet×7; other×3 | 0 | {} | — |
| rev5: R4 again on inner exit gate | [("outer", 2), ("inner", 2)] | 46 | 13 | AgainNamesNestedGate | clean | 0 | {} | — |
| rev5: feature, refinements (rev5_refined) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {} | — |
| rev4: N1 side-branch chain | [("review", 2)] | 182 | 3 | accept | at-most-once×2; ceiling×2 | 0 | {} | — |
| rev4: N2 crash (AfterStopOnly) | [] | 4081 | 962 | accept | final-records×3; (held terminals 296) | 3 | {} | — |
| rev4: N2 crash (Unconditional) | [] | 1299 | 348 | accept | admitted-nondet×8; final-records×9 | 3 | {} | — |
| rev4: N3 final join | [("review", 2)] | 29 | 3 | SingleAttachmentViolated | clean | 0 | {} | — |
| rev4: N5 overlapping pair, nested | [("la", 2), ("lb", 2)] | 590 | 73 | accept | at-most-once×1; other×1 | 0 | {} | — |
| rev3: F2 side branch | [("review", 3)] | 128 | 4 | accept | at-most-once×2; ceiling×2 | 0 | {} | — |
| rev3: F3 side-branch join | [("review", 2)] | 57 | 3 | accept | at-most-once×1; ceiling×1; other×2 | 0 | {} | — |
| rev3: F3 join (rule 0, no check) | [("review", 2)] | 61 | 3 | accept | other×2 | 0 | {} | — |
| rev3: F5 nested back-edge | [("outer", 2), ("inner", 2)] | 73 | 21 | accept | other×1 | 0 | {} | — |
| rev3: F6 merge precedence | [] | 445 | 92 | accept | undecided×3 | 3 | {} | — |
| rev3: F7 back-edge from fold | [("review", 3)] | 29 | 4 | UndecidedBackEdgeInput | clean | 0 | {} | — |
| rev3: two outer rounds (F11 flag) | [("prep", 2), ("plan", 2), ("implement", 2)] | 25753 | 5403 | accept | clean | 4 | {("escalate", 2), ("implement", 3)} | — |

### 11.6 Convergence

| Run | Revision verified | Findings | Major | Moderate | Minor | Editorial | Tests at end |
|---|---|---|---|---|---|---|---|
| 0.1 | 3 | F1–F11: 11 | 3 | 3 | 5 | 0 | — |
| 0.2a | 4 | N1–N6: 6 | 1 | 2 | 2 | 1 | — |
| 0.2c | 5 | R1–R6: 6 | 1 | 3 | 1 | 1 | — |
| 0.2e | 6 | S1–S5: 5 | 0 | 1 | 3 | 1 | 103 |
| 0.2g | 7 | T1–T4: 4 | 0 | 2 | 2 | 0 | 116 |
| 0.5 | 8 | U1–U5: 5 | 2 | 2 | 1 | 0 | 136 |

**Reading the trend.** Revision 8 rewrote the resolution rule, and the two Majors are in the new text, as the fold rule predicts.
- U2 is a wording slip with a one-word fix.
- U4 contradicts M2's own fix, the claim at dispatch, so §4.8 needs one sentence.
- U1 and U3 need real rules, but both are executable as `rev8_refined()`, which changes no plan specimen and makes the walk equal to the earlier case rules everywhere.
- Round 4 should review §5.4's first-hit and bound sentences and §4.4's classification together.

**Still not modelled.** These are as in §10.6. In addition, worker leases are modelled only as the fence, and §5.5 lineage beyond one crash is not modelled.

**Run.** 136 tests in 4 min 11 s of wall time, including the build. The survey alone takes 164 s, up from 118 s, mostly for the shadow comparison. Peak RSS is about 650 MB, and the target directory is 1.0 GB.

## 12. Revision 8.1 verification (phase 0.5b)

**Specification.** Plan revision 8.1 at `a2fd91fc`: §5.4 (the causally latest `P`, U2), §4.4 (most-recent previous-visit reads as an owner decision, U1; the required-skeleton classification, U3), §4.8 (the dispatch claim is the fence, U4), §4.4/§5.4 (undeliverable reads, U5), the §2.3 and §2.5 comments, and §11 case 26.

**Configuration.**
- `Config::default()` is the revision-8.1 reading:
  - `walk_first = Latest`;
  - `prev_visit = RequiredSkeleton`;
  - `undeliverable_refused`;
  - `most_recent_semantics` (property 4's 8.1 form);
  - everything else as revision 8, `recovery = FencedDispatched` included.
- `Config::rev8()` is the previous default, unchanged. `rev8_literal()` and `rev8_refined()` are now based on it, and every revision-8 pin in `tests/rev8_findings.rs` runs under `rev8()`.
- `walk_previous_bound` (U1's proposal) is kept as a switch, off by default. Under 8.1 it is the wrong semantics, and property 4 says so (§12.2).

**Added to the model.**
- **`WalkFirst::Latest`.** The walk collects every Activation of `P` in the bounded history, not only the first one met on each path, and keeps those that no other one causally follows. `Engine::shadow_first` re-resolves every admission under another `WalkFirst` (`explore_shadow_first`).
- **`PrevVisitRule::RequiredSkeleton` (§4.4, U3).** One construction, with no iteration and no subset enumeration:
  1. the required skeleton is every edge except optional inputs and `again`/`previous`;
  2. loops and members are computed on it, with only `again`/`previous` as back-edge dependencies, closed under nesting;
  3. an optional input of `M` from `P` is previous-visit when `M` and `P` share a loop and `P` is not a required-skeleton ancestor of `M`, belonging to the innermost such loop.
  
  A required cycle is then a cycle in the skeleton and is refused as `UnboundedCycle`.
- **`UndeliverableInput` (U5).** An optional input is undeliverable when the walk could never find its producer in any visit:
  - for a previous-visit input, the producer reaches none of its loop's `again`/`previous` producers;
  - for any other optional input, the producer reaches no source of a required edge into the reader.
  
  Reachability follows every dependency, across visits too, except reads that are themselves undeliverable. That makes it a greatest fixpoint, but a monotone one, from "everything deliverable". An undeliverable input is exempt from the timing refusals (`UndecidedOptionalInput`, `UndecidedBackEdgeInput`).
- **Property 4 in its 8.1 form (`most_recent_semantics`).**
  - No input crosses the reader's enclosing-visit bound (its scope path minus the last element).
  - A previous-visit read of loop `L` returns the latest fact of its producer (an Activation or a cohort result, by visit path) in an earlier visit of `L` within the same parent visit. It is absent only when there is no such fact, or when that fact did not produce the slot. It never returns anything older.
  - Other reads keep the revision-7 check, a same-visit read from this visit.
  - The form is not vacuous. Under it, `walk_previous_bound`, which gives `e#3` nothing in `conditional_previous`, is a violation (`e#3:e received nothing but the latest earlier p in the round is e#1:p`).
- **New specimens:**
  - `mutual_required_readers`;
  - the hunt cases `nested_outer_previous` (V1), `parallel_previous` (H2), `reuse_conditional_previous` (V2), `conditional_previous_nested` (H4) and `same_visit_bypass` (V3).
- **Tests.** `tests/rev81_findings.rs` (16 tests). `tests/mutations.rs` now pins the 8.1 codes, and the survey has 8.1 rows next to `rev8:` comparison rows.

### 12.1 U1–U5 under revision 8.1

| # | Status | Evidence |
|---|---|---|
| U1 | **Holds as owner-chosen semantics.** | `conditional_previous`: `e#3` gets `e#2:p`, or `e#1:p` when visit 2 skipped `p`, and nothing on visit 1. In §2.3, `escalate` gets the most recent review population. Both are clean under 8.1's property 4, at budgets 2 and 3. Under `rev8()` the same rows are `stale×1`. |
| U2 | **Resolved.** | `Latest` equals revision 8's maximal first hits in every explored state of 25 specimens (`latest_equals_maximal_first_hits`: 0 differences). §2.2's `decide#2` reads `summarize#2`. |
| U3 | **Resolved.** | Exactly one classification on every specimen (34 rituals checked). It equals revision 8's unique fixpoint wherever revision 8 had one. Of the two-solution cases: §2.5 with `review` reading `attempt.context` gets `review→code[2]`, accepted and clean. The nested downstream reader gets `ic→m[1]` in `oe`, accepted and clean. Mutual optional readers get both reads as previous-visit, accepted and clean (`a#n` reads `b#(n−1)`). Mutual **required** readers are refused (`UnboundedCycle`). |
| U4 | **Resolved.** | Every crash case terminates with no held member, no open terminal and no orphan: `fail_fast_group` (one crash; crash plus dispatch), `fail_fast_pair` (one and **two** crashes anywhere, with dispatch), `repair`, `coding_agent` with a crash anywhere, and the §2.3 crash rows (74,612 states, 4,235 fenced terminals, clean). `rev8_literal()` still strands the member. |
| U5 | **Resolved.** | The side branch (`optional from side branch`, §4.4's `audit` example) is refused as `UndeliverableInput`, not for timing. A loop member that can still be running at the anchor (`optional from running member`) is in the history through an earlier visit, so it stays `UndecidedOptionalInput` under §4.1's rule. Mo6's S2 and T4 keep `TemplateInputNotAncestor`. |

### 12.2 New findings against revision 8.1 (the hunt)

| # | Severity | Rule | One line |
|---|---|---|---|
| V1 | Moderate | §4.4 vs §5.4 (nested restart) | An inner member's previous-visit read of an outer-loop producer is accepted, but the walk can never deliver it. |
| V2 | Minor | §4.4 exact reuse | A previous-visit input does not vary by visit when its producer is conditional (U1), so "a previous-visit input" does not make exact reuse safe. |
| V3 | Moderate | §3.1, §5.4 table, §4.1 | A read classified *same-visit* returns an earlier visit's fact when the alternative that held bypasses the producer. |
| V4 | Editorial | §4.4 located messages | Under U3's construction, `NonOptionalBackEdgeInput` cannot occur, so the "add `optional = true`" message has to come from the cycle refusal. |

#### V1 (Moderate): an inner member reads the outer loop's previous visit

**Case:** `nested_outer_previous`, budgets `oe = 2`, `ie = 2`.
- `oe` is the outer loop and `ie` the inner loop. The inner gate `ic` optionally reads `og.notes`, where `og` is the outer gate and runs after the inner loop.

**Result.**
- §4.4 classifies the read as a previous-visit input of `oe`, "the innermost loop containing both". It is deliverable by U5's test, because `og` is `oe`'s `again` source, so it is accepted.
- §4.4 says it resolves to "the most recent fact … in an earlier visit of the innermost loop containing both … within the same parent visit", which is `og` in `oe#(n−1)`.
- §5.4's walk is bounded by `ic`'s enclosing visit, `oe#n`, so it never finds that `og`. The read is absent on every visit (`stale×2`: `oe#2/ie#1:ic received nothing but the latest earlier og in the round is oe#1:og`). The case rules give `oe#1:og` (2 shadow differences).

**Which side is right.** §5.4 and §2.5 ("the walk never leaves the current feature round"). §4.4's sentence overstates the reach.

**Proposed.** Refuse it as undeliverable: "a previous-visit input whose loop is not the reader's innermost loop could never be delivered; read it through a `state` of that loop". This also predates 8.1 in the model (revision 8's walk is the same), but 8.1's wording now states the contradicting rule explicitly.

#### V2 (Minor): a previous-visit input need not vary

**Case:** `reuse_conditional_previous`, budget `job = 4`.
- `job` has `reuse = "exact"` and outcomes `a` and `b`. It reads `p.note` as a previous-visit input, and `p` runs only after `job: a`.

**Result.**
- `job#2`, `job#3` and `job#4` can all read `job#1:p`. Once a visit k ≥ 2 says `b`, every later visit has the same key, and is replayed `b` until exhaustion. `b` is never followed by `a`.
- It is accepted, and every property holds, since the replay is of truly identical inputs.

**Assessment.**
- §4.4's eligibility list ("`iteration.number`, a `state` slot, or a previous-visit input") is meant to prevent "visit 1's `retry` replayed until exhaustion". Under U1 it does not, from the first visit that skips the producer.
- Under the previous-visit bound the key would repeat too ("absent" twice), but less often. So this is a wording issue, not a soundness one.

**Proposed.** Count a previous-visit input as varying only when its producer is a once fact of every continuing visit, or drop it from the list.

#### V3 (Moderate): a same-visit read reaches an earlier visit

**Case:** `same_visit_bypass`, budget `e = 2`.
- `m` has `when = any[p resolved, g: fail]` and reads `p.out` optionally. `p` has `when = g: pass`.
- `p` is a required-skeleton ancestor of `m`, so §4.4 classifies the read as same-visit, and §4.1's decided rule holds: under `g: fail`, `p` cannot be admitted in this visit.

**Result.** On a `g: fail` visit, the walk passes `e#2` and continues into visit 1: `m#2` receives `e#1:p`. The engine records `cross-visit-join` and the revision-7 check `stale` (`e#2:m received e#1:p`). The case rules give nothing.

**Which side is wrong.**
- §3.1 bullet 1 and §5.4's table ("a Summon earlier in the same visit gives this visit's fact") are wrong here.
- §4.1 is incoherent: "impossible to admit in the visit the input resolves to" is evaluated for visit n, but the input resolves to visit n−1.
- `giwri graph` would mark the read same-visit.

**Proposed.** Choose between two options:
- extend U1 explicitly to every in-loop read ("the most recent in the round; this visit's when it ran"), classify such reads as previous-visit-capable, and require them to be optional;
- or bound reads classified same-visit to the reader's own visit.

U1's owner decision covers previous-visit reads only, so this needs an owner call.

#### V4 (Editorial): `NonOptionalBackEdgeInput` is unreachable

- Under U3's construction, a non-optional read of a later member is a required cycle, refused as `UnboundedCycle` ("non-optional back-edge" and mutual required readers).
- §4.4's located message for `review.notes` ("add `optional = true`") must therefore come from the cycle refusal. The cycle refusal has to recognize that making the read optional would close the cycle through a loop.

#### Hunted, no defect

- **H2: the latest fact two visits back, decided at admission.** In `parallel_previous`, `p` runs in parallel with the gate `g`, and only `q` reads it.
  - When visit n−1 continues through `g: fail`, the walk deterministically returns `p#(n−2)` while `p#(n−1)` exists. Property 4 flags `received e#1:p but the latest earlier p in the round is e#2:p`.
  - The checker refuses it (`UndecidedBackEdgeInput`), so soundness holds. The message says "may still be running", which is true here.
  - With `p` gated so that it is never admitted on such a visit (`conditional_previous`), it is accepted and clean.
- **H4: nested restart with U1.** In `conditional_previous` nested in an outer loop (1,633 states), attempt 1 of every outer round gets nothing, and the inner read reaches back past a visit that skipped `p` within the round, never into the last round. It is clean.
- **Reuse keys and resolved origin.** The model's reuse key is the resolved facts, origin included. The visit an input comes from varies under U1, but that changes the key only when the fact changes, so beyond V2 nothing new was found. Reuse across outer rounds (attempt 1 of each round reads the same absences) is the landed exact-reuse behaviour and is unchanged by 8.1.

### 12.3 Regressions and soundness

- **Plan specimens.** None is refused under 8.1. Every revision-8 pin passes under `rev8()`, and every older preset reproduces.
- **Survey rows that changed** (all others are identical to §11.5):

| Row | Revision 8 | Revision 8.1 |
|---|---|---|
| U1 conditional previous; U1 feature (budgets 3) | accept, `stale×1` | accept, clean |
| U3 review context; mutual readers; nested downstream reader | `AmbiguousPreviousVisit` | accept, clean |
| U5 optional from side branch | `UndecidedOptionalInput` | `UndeliverableInput` |
| non-optional back-edge | `NonOptionalBackEdgeInput` | `UnboundedCycle` (V4) |
| split without when | 125 states, 11 codes, including `AmbiguousPreviousVisit` | 10,491 states, `ExitNotExclusiveWithAgain`, `NonExclusiveAlternatives`, `ScopeInconsistent`, `UndecidedBackEdgeInput`, `UndecidedOptionalInput`; defect exhibited |
| back-edge input from a nested side branch | 590 states, 4 codes | 54 states, `UnboundedCycle`, `UndeliverableInput`; defect exhibited |

- **Mutations.** All are still refused. The side-branch guardrail now refuses as `UndeliverableInput`, and the non-optional back edge as `UnboundedCycle`.
- **Soundness.** Every accepted 8.1 row explores clean, except V1 and V3, which are recorded as `Documented`.

### 12.4 Survey under revision 8.1 (new and changed rows)

| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying | walk≠cases |
|---|---|---|---|---|---|---|---|---|
| U1 feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | clean | 4 | {} | 20 of 89892 |
| rev8: U1 feature (budgets 3) | [("prep", 1), ("plan", 3), ("implement", 3)] | 4730 | 996 | accept | stale×1 | 4 | {} | 20 of 89892 |
| U5 optional from side branch (undeliverable) | [("review", 2)] | 66 | 6 | UndeliverableInput | clean | 0 | {} | 2 of 361 |
| non-optional back-edge | [("review", 2)] | 2 | 1 | UnboundedCycle | clean | 0 | {} | 0 of 10 |
| split without when | [("prep", 1), ("plan", 1), ("implement", 2)] | 10491 | 290 | ExitNotExclusiveWithAgain,NonExclusiveAlternatives,ScopeInconsistent,UndecidedBackEdgeInput,UndecidedOptionalInput | at-most-once×2; stale×1; ceiling×2; other×1 | 4 | {} | 8 of 82231 |
| back-edge input from a nested side branch | [("outer", 2), ("inner", 2)] | 54 | 8 | UnboundedCycle,UndeliverableInput | at-most-once×1; ceiling×1 | 0 | {} | 3 of 435 |
| U3 §2.5 review also reads attempt.context | [("attempt", 3)] | 24 | 5 | accept | clean | 0 | {} | 0 of 215 |
| rev8: U3 §2.5 review also reads attempt.context | [("attempt", 3)] | 7 | 2 | AmbiguousPreviousVisit,NonOptionalBackEdgeInput,UndecidedBackEdgeInput,UndecidedOptionalInput,UniformLiftingViolated | clean | 0 | {} | 0 of 22 |
| U3 §2.5 review reads attempt.context (rev8_refined) | [("attempt", 3)] | 24 | 5 | accept | clean | 0 | {} | 0 of 215 |
| U3 mutual readers | [("e", 3)] | 26 | 4 | accept | clean | 0 | {} | 0 of 251 |
| rev8: U3 mutual readers | [("e", 2)] | 5 | 1 | AmbiguousPreviousVisit,UndecidedOptionalInput | clean | 0 | {} | 1 of 11 |
| U3 mutual required readers | [("e", 2)] | 2 | 1 | UnboundedCycle | clean | 0 | {} | 0 of 10 |
| U3 nested downstream reader | [("oe", 2), ("ie", 2)] | 77 | 21 | accept | clean | 0 | {} | 0 of 1429 |
| rev8: U3 nested downstream reader | [("oe", 2), ("ie", 2)] | 3 | 1 | AmbiguousPreviousVisit,OverlappingLoops | clean | 0 | {} | 0 of 20 |
| U3 nested downstream reader (rev8_refined) | [("oe", 2), ("ie", 2)] | 77 | 21 | accept | clean | 0 | {} | 0 of 1429 |
| U1 conditional previous producer | [("e", 3)] | 72 | 15 | accept | clean | 0 | {} | 1 of 1497 |
| rev8: U1 conditional previous producer | [("e", 3)] | 72 | 15 | accept | stale×1 | 0 | {} | 1 of 1497 |
| U1 conditional previous (rev8_refined) | [("e", 3)] | 72 | 15 | accept | clean | 0 | {} | 0 of 1497 |
| V1 inner member reads outer previous visit | [("oe", 2), ("ie", 2)] | 73 | 21 | accept | stale×2 | 0 | {} | 2 of 1302 |
| H2 parallel producer, latest two visits back | [("e", 3)] | 306 | 31 | UndecidedBackEdgeInput | stale×3 | 0 | {} | 4 of 2972 |
| V2 exact reuse, conditional previous producer | [("job", 4)] | 84 | 19 | accept | clean | 0 | {} | 3 of 2804 |
| H4 nested conditional previous | [("oe", 2), ("e", 3)] | 1633 | 465 | accept | clean | 0 | {} | 2 of 136234 |
| V3 same-visit read, producer bypassed | [("e", 3)] | 114 | 22 | accept | stale×3; other×3 | 0 | {} | 3 of 3656 |

The full table (135 rows) is printed by `cargo test --test survey -- --nocapture`.

### 12.5 Convergence

| Run | Revision verified | Findings | Major | Moderate | Minor | Editorial | Tests at end |
|---|---|---|---|---|---|---|---|
| 0.5 | 8 | U1–U5: 5 | 2 | 2 | 1 | 0 | 136 |
| 0.5b | 8.1 | V1–V4: 4 | 0 | 2 | 1 | 1 | 152 |

**Reading the trend.**
- 8.1 resolves U2–U5 as worded, and U1 holds as the owner chose it.
- No new Major finding.
- Both Moderates are U1's reach meeting a sentence written for the case rules: §4.4's "innermost loop containing both" (V1), and §3.1's "same visit gives this visit's fact" (V3).
- Round 4 should review §3.1 bullet 5, §4.1's "the visit the input resolves to", and §4.4's resolution sentence together.

**Run.** 152 tests in 4 min 20 s of wall time, including the build. The survey takes 178 s. Peak RSS is 620 MB, and the target directory is 1.2 GB.

## 13. Revision 8.2 verification (phase 0.5d)

**Specification.** Plan revision 8.2 at `a4a56579`: §3.1 bullet 5, §4.1 "Decided at the anchor", §4.4 steps 1–4, "Previous-visit inputs" and "Stateless retry and exact reuse", the §5.4 table, §11 fixtures 31–33, and the §16 V-table.

**Configuration.**
- `Config::default()` is `Config::rev8_2()`: revision 8.1 plus
  - `prev_visit = RequiredSkeletonBypass` (§4.4 step 3's second clause, V3);
  - `bypass_quantifier = SomeState` and `decided_current = Ancestors`, the readings under which 8.2's claims hold (W1, W3);
  - `most_recent_current` (property 4's 8.2 form);
  - `outer_previous_refused` (step 4, V1);
  - `reuse_previous_every_again` and `reuse_feeds_transitive` (V2, W4);
  - `cycle_suggests_optional` (V4).
- `Config::rev8_1()` is the previous default, unchanged. Every 8.1 pin in `tests/rev81_findings.rs` now runs under it, and the survey keeps its 8.1 hunt rows as `rev8.1:` rows.
- `Config::rev8_2_literal()` takes the other reading of 8.2's two-reading sentences: §4.1 applied to every previous-visit input in the reader's current visit, and "makes `P` impossible" over every state satisfying the alternative.
- `Config::rev8_2_refined()` adds this run's proposal for W2 (`bypass_scope`).

**Added to the model.**
- **Step 3's bypass clause.** It is computed, not syntactic. `Model::compile` compiles the 8.1 model, and the §7.1 analysis records, per reader, input and admission alternative, whether some reachable state satisfying the alternative has the producer `Unadm { may: false }` in the visit (`checker::bypassed`). The model is then compiled again with those inputs classified previous-visit, and the analysis is re-run on it. A different answer would be refused as `PreviousVisitUnstable`.
  - This never fired: reclassifying a bypassed read leaves the skeleton ancestry, the loops, the members and the scopes unchanged, because the producer stays a required ancestor through the alternative that names it.
  - Candidates are optional reads of a Summon from a producer that is a required-skeleton ancestor of it, with the two sharing a loop by membership. Under `bypass_scope`, a non-member whose computed scope is inside the producer's loop is a candidate too.
- **§4.1 in the reader's current visit (`DecidedCurrent`).**
  - `Skip`: 8.1, where a previous-visit input is checked only at its visit's admission.
  - `Literal`: every optional input, previous-visit ones included, at the anchor.
  - `Ancestors`: a previous-visit input is checked at the anchor only when its producer is a required-skeleton ancestor of the reader, which in practice means only bypassed reads.
- **Step 4 (`OuterVisitUnreachable`).** A previous-visit input whose loop strictly encloses the reader's innermost loop is refused, with the §4.4 message, and is then exempt from the timing refusals.
- **Exact reuse.** The check now runs after the analysis. A previous-visit input counts as varying only when no continuing state of its loop has the producer `Unadm { may: false }`.
- **V4.** On an `UnboundedCycle`, each non-optional read on the residual cycle is made optional in a probe compilation. Where the probe is acyclic and classifies the read previous-visit, the read is named in `Model::closable_reads` and in the refusal message.
- **Property 4, 8.2 form.** A previous-visit read of loop `L` must return the latest `P` in the reader's current visit of `L` that is in the causal closure of its anchors (`Engine::causal_closure`). If there is none, it must return the latest earlier `P` in the round, as in 8.1. The form is not vacuous: with 8.1's form, `same_visit_bypass` reports `e#2:m received e#2:p but the latest earlier p in the round is e#1:p`.
- **New specimens:**
  - fixture forms: `nested_outer_state` (31, accepted) and `reuse_always_previous` (33, accepted);
  - hunt cases: `transitive_bypass` (W3), `bypass_racing`, `bypass_mixed`, `bypass_side_branch`, `bypass_side_reader` (W2) and `loopless_required_readers`.
- **Tests.** `tests/rev82_findings.rs` (12 tests). The survey has 17 new 8.2 rows.

### 13.1 V1–V4 under revision 8.2

| # | Status | Evidence |
|---|---|---|
| V1 | **Resolved.** | `nested_outer_previous` is refused with exactly one refusal, `OuterVisitUnreachable`: "`ic input 1: og is in loop oe, which encloses ic's loop ie. ie starts afresh in each oe visit, so an earlier oe visit is never reachable. Declare oe.state …`". `nested_outer_state` (`oe.state.notes`, `previous = og.notes`) is accepted and explores clean. `oe#2/ie#1:ic` and `oe#2/ie#2:ic` read `oe#1:og`, and visit 1 reads the `initial`. §11 fixture 31 holds. |
| V2 | **Resolved, with W4.** | `reuse_conditional_previous` is refused (`ExactReuseWithoutVaryingInput` only). `reuse_always_previous` (`p` after `job`, `g` after `p`) is accepted and clean, and a `b` visit can be followed by an `a` visit. The stateless retry without a varying input is still refused, and with `iteration.number` it is still accepted. §11 fixture 33 holds only under the transitive reading of "feeds" (W4). |
| V3 | **Resolved as worded, with W2 and W3.** | `same_visit_bypass` is classified `p→m[0]` (previous-visit, loop `e`), accepted, and explores clean at budget 3: no stale read, no cross-visit join, and no undecided or late-appearance report. `e#2:m` reads `e#1:p` after `g: fail` and `e#2:p` after `g: pass`, and `e#1:m` reads nothing. §11 fixture 32 holds. The decided check stays a check in the current visit: `bypass_mixed` (where `p` may still be running under `g: fail`) is classified but refused, `UndecidedOptionalInput`. `bypass_racing` (where `p` is never impossible) is not classified and stays refused. `bypass_side_branch` is clean. The classification is stable on every case. |
| V4 | **Resolved.** | The required-cycle refusal names the closable read. `non_optional_back_edge` gives `decide→review[2] in review`. §2.5 with `review.notes` made required gives `review→code[2] in attempt`. Mutual required readers give both reads. Two root Summons reading each other give nothing, since no loop closes that cycle. |

### 13.2 New findings against revision 8.2

| # | Severity | Side | One line |
|---|---|---|---|
| W1 | Moderate | plan | §4.1's decided rule, applied as worded to previous-visit inputs in the reader's current visit, refuses §2.5 and every read of a downstream producer. |
| W2 | Moderate | plan | Step 3 requires `M` and `P` to share a loop, so V3 survives for a non-member reader that lives in the loop's visit. |
| W3 | Minor | plan | "Some admission alternative of `M` makes `P` impossible" must mean "in some reachable state satisfying it", or V3 survives one step removed. |
| W4 | Minor | plan wording; spike miss in 0.5b | "A member whose outcome feeds its own loop's `again`" is direct in the model up to 8.1, so V2's case never reached the eligibility rule. Fixture 33 needs the transitive reading. |
| W5 | Editorial | plan | §4.1's "because its presence would depend on timing" is not why such reads are refused under the walk. §4.4's V1 message omits the required `initial`. |

#### W1 (Moderate): §4.1 as worded refuses downstream previous-visit reads

**Case:** `coding_agent` (§2.5) under `Config::rev8_2_literal()`. Also `coding_agent_nested`, `coding_agent_review_context`, `nested_downstream_reader` and `mutual_readers`.

**Result.**
- §4.1 says the producer "must already have its final record … in the reader's current visit, or be impossible to admit there".
- `code#n` reads `review.notes` and its own `code.work`. At `code#n`'s anchor, `review#n` and `code#n` have not run and will run in this attempt, so they are neither final nor impossible. The literal rule refuses both reads (`code input 2: review may still be running at the anchor`), so the §2.5 plan specimen is refused.
- The sub-bullet "Previous-visit inputs use this same rule, at the admission of the visit they are read in" does not rescue it: at visit n's admission `review#n` is not impossible either.

**Which side is wrong.** The plan. The rule is right for a producer that can be upstream of the reader in this visit (V3's bypass). For a producer downstream of the reader, this visit's fact is never in its history, so there is nothing to decide in the current visit.

**Proposed.** "In the reader's current visit, a producer that is a required-skeleton ancestor of the reader must already have its final record, or be impossible to admit there. A producer that is not one is never in this visit's history. Either way the walk then continues into earlier visits, decided when the reader's visit was admitted (§4.4)." That is `DecidedCurrent::Ancestors`, the model's default, under which all five cases are accepted and explore clean.

Separately, "earlier visits, which are all final" is true of accepted Rituals only because §4.4's check at the visit's admission refuses the rest. In H2's `parallel_previous`, `p#(n−1)` can still be running when visit n is admitted, and it stays refused (`UndecidedBackEdgeInput`). The sentence should cite that check, not state finality as a fact.

#### W2 (Moderate): bypass by a non-member reader

**Case:** `bypass_side_reader`, budget `e = 3`.
- `same_visit_bypass`, except that the gate `q` runs after `p` or on `g: fail` (`when = any[p resolved, g: fail]`) and does not read `m`.
- So `m` is a side branch: a non-member whose computed scope is `e`'s visit. `p` is upstream of the next visit.

**Result.**
- Step 3 requires "`M` and `P` share a loop". Membership is the §5.2 path from the entry to a back-edge dependency, so `m` shares no loop with `p`, and the read stays same-visit.
- On a `g: fail` visit, the walk from `m#n` runs `g#n ← e#n ← q#(n−1) ← p#(n−1)`, because `m`'s bound is the start of `e`'s parent visit, not of `e#n`.
- It is accepted, and explores with `stale×3` (`e#2:m received e#1:p`) and `other×3` (`cross-visit-join: m in e#2 consumes e#1:p from e#1`). That is V3 exactly.

**Which side is wrong.** The plan. The classification must cover every reader whose walk can enter an earlier visit of `P`'s loop. That is any reader whose scope (§5.2) lies inside that loop, not only its members. Revision 8.1's first clause has the same gap in principle, but a non-member reading a non-ancestor member is already refused as undeliverable or undecided, so only the bypass clause exposes it.

**Proposed.** Step 3: "An optional input of `M` from producer `P` is a previous-visit input when `P` is in a loop whose visit holds `M` (`M` is a member, or `M`'s scope (§5.2) is inside the loop) and either …". It belongs to the innermost such loop. Under `Config::rev8_2_refined()` the read is classified `p→m[0]` in loop `e`, is accepted, and explores clean. On the 26 accepted specimens the switch classifies nothing new, and they stay accepted.

#### W3 (Minor): the bypass clause's quantifier

**Case:** `transitive_bypass`, budget `e = 3`.
- `m` has one alternative: its required read of `k.r`. `k` has `when = any[p resolved, g: fail]`, and `m` optionally reads `p.out`.

**Result.**
- In the states satisfying `m`'s only alternative, `p` has either run (`g: pass`) or is impossible (`g: fail`).
- Read as "the alternative makes `P` impossible", that is, in every state satisfying it, nothing is classified (`BypassQuantifier::EveryState`, in `rev8_2_literal()`). On `g: fail` visits `m` then receives the previous visit's `p`: `stale×3; other×3`, which is V3 again, one step removed.
- Read as "in some state satisfying it" (`SomeState`, the default), the read is classified `p→m[1]`, and the case is accepted and clean. On the direct `same_visit_bypass` the two readings agree.

**Which side is wrong.** The plan's wording, which admits the universal reading.

**Proposed.** "… or some reachable state satisfying an admission alternative of `M` (§7.1) has `P` impossible in `M`'s visit."

#### W4 (Minor): "feeds its own loop's `again`"

**Case:** `reuse_conditional_previous`, §11 fixture 33.

**Result.**
- `job`'s outcome is named by `g`'s `when` (`any[p resolved, job: b]`), and `g`'s outcome is the `again`. Nothing names `job` in `again` itself.
- Up to 8.1 the model read "a member whose outcome feeds its own loop's `again`" as named directly in `again`. So in 0.5b, V2's case was accepted because the eligibility rule never applied to it, not because a previous-visit input satisfied it. FINDINGS §12.2 (V2) did not notice this. Its conclusion that the key repeats still stands, but its account of the checker's reason was wrong. Under `rev8_1()` with only `reuse_feeds_transitive` added, the case is accepted. Under 8.2 with only `reuse_previous_every_again` removed, it is accepted too. Both switches are needed for fixture 33.

**Which side is wrong.** The plan's wording is ambiguous, and the spike misread its own V2 result.

**Proposed.** Say what "feeds" means. The model's reading, which fixture 33 needs, is "named in `again`, or in the `when` of a loop member whose outcome feeds `again`". Whether a data dependency (an output slot read by the gate) also counts is for the plan to decide. A replayed output is replayed into a gate that re-runs, so it is the weaker case.

#### W5 (Editorial)

- **§4.1's rationale.** "Validation refuses the input otherwise, because its presence would depend on timing." Under the walk it would not. In `bypass_mixed` the read is refused at the anchor (`p` may still be running under `g: fail`). With the current-visit check skipped, it is accepted and explores clean: the walk never meets `p#n` under `g: fail`, however early it finished, and returns `p#(n−1)` deterministically. The refusal is a guard against a read whose author likely expects this visit's fact, as U5 found for optional reads generally. It is not a determinism requirement. The rule is fine, and the reason should say so.
- **§4.4's V1 message.** "Declare `oe.state.notes` with `previous = og.notes`" omits the `initial` that every `state` needs (§4.4 "State and iteration"). It should say "with an `initial` and `previous = og.notes`". Fixture 31's accepted form needs one: `nested_outer_state` uses `initial = project.capture`.

#### Hunted, no defect

- **Stability of the bypass classification.** It is computed on the 8.1 model and re-checked on the classified model. It is stable on every specimen and survey row, and `PreviousVisitUnstable` never fires. Reclassifying a bypassed read changes no ancestry, so continuation-only status, scopes and members are unchanged.
- **A bypassed side branch whose producer never reaches the next visit** (`bypass_side_branch`). It is not undeliverable, because this visit's `p` is delivered after `g: pass`. It is absent after `g: fail`, and clean. The model's U5 test had to learn that a bypassed read is deliverable in its own visit. That was a model-side fix, and the plan's wording ("can never be in the history") already covers it.
- **H2 under 8.2.** It is still refused (`UndecidedBackEdgeInput`), with the same `stale×3` exhibited.

### 13.3 Regressions and soundness

- **Plan specimens.** None changes verdict.
  - The 26 accepted specimens and §11 cases of earlier runs stay accepted and explore clean under 8.2, with the same classification as 8.1 and no bypassed read (`every_specimen_holds_under_8_2`).
  - The 17 other specimens keep their refusal codes exactly (`verdicts_unchanged_under_8_2`).
  - The survey carries over 133 rows from §11.5/§12.4. 130 are identical in states, checker verdict and exploration result. The three that changed are the V1, V2 and V3 rows, which now follow 8.2.
- **Earlier presets.** Every revision-8.1 pin passes under `rev8_1()`, every revision-8 pin under `rev8()`, and every older preset reproduces.
- **Soundness.** Every accepted 8.2 row explores clean, except W2's `bypass_side_reader`, which is recorded as `Documented`. The one refused-but-clean row is `bypass_mixed`, recorded as `Spurious` (W5).

### 13.4 Survey under revision 8.2 (new and changed rows)

| case | budgets | states | checker | exploration |
|---|---|---|---|---|
| V1 inner member reads outer previous visit | [("oe", 2), ("ie", 2)] | 73 | OuterVisitUnreachable | stale×2 |
| V1 the same read through oe.state.notes | [("oe", 2), ("ie", 2)] | 73 | accept | clean |
| V2 exact reuse, conditional previous producer | [("job", 4)] | 84 | ExactReuseWithoutVaryingInput | clean |
| V2 exact reuse, producer on every visit | [("job", 4)] | 212 | accept | clean |
| V3 same-visit read, producer bypassed | [("e", 3)] | 114 | accept | clean |
| W3 bypass one step removed | [("e", 3)] | 128 | accept | clean |
| rev8.2 literal: W3 bypass one step removed | [("e", 3)] | 128 | accept | stale×3; other×3 |
| V3 bypass racing a parallel producer | [("e", 2)] | 162 | UndecidedOptionalInput | stale×1; other×1 |
| V3 bypass, producer sometimes running | [("e", 2)] | 93 | UndecidedOptionalInput | clean |
| V3 bypass by a side branch (never upstream of the gate) | [("e", 3)] | 963 | accept | clean |
| W2 bypass by a non-member reader | [("e", 3)] | 548 | accept | stale×3; other×3 |
| W2 bypass by a non-member reader (rev8_2_refined) | [("e", 3)] | 548 | accept | clean |
| rev8.2 literal: §2.5 coding agent | [("attempt", 3)] | 24 | UndecidedOptionalInput | clean |
| V4 loopless required readers | [] | 1 | UnboundedCycle | clean |

The `rev8.1:` rows reproduce §12.4's V1, V2, V3, H2 and H4 rows exactly. The full table (150 rows) is printed by `cargo test --test survey -- --nocapture`.

### 13.5 Convergence

| Run | Revision verified | Findings | Major | Moderate | Minor | Editorial | Tests at end |
|---|---|---|---|---|---|---|---|
| 0.5 | 8 | U1–U5: 5 | 2 | 2 | 1 | 0 | 136 |
| 0.5b | 8.1 | V1–V4: 4 | 0 | 2 | 1 | 1 | 152 |
| 0.5d | 8.2 | W1–W5: 5 | 0 | 2 | 2 | 1 | 164 |

**Reading the trend.**
- 8.2 resolves V1–V4. Every fixture (31–33) holds under the readings above.
- No Major finding.
- Both Moderates are again a sentence written for one shape meeting U1's reach. §4.1's current-visit rule was written for the bypass and catches every downstream read (W1). Step 3's "share a loop" was written for members and misses side branches in the visit (W2).
- W1 and W2 have one-sentence fixes, which the model runs as `DecidedCurrent::Ancestors` (the default) and `bypass_scope` (`rev8_2_refined()`).
- Round 4 should review §4.1 "Decided at the anchor" and §4.4 step 3 together. Both now depend on "can `P` be upstream of `M` in this visit", and the plan could define that once.

**Run.** 164 tests in 4 min 31 s of wall time, including the build. The survey takes 177 s. Peak RSS is 646 MB.

## 14. Revision 8.3 verification (phase 0.5f)

**Specification.** Plan revision 8.3 at `b8e38106`: §4.4 step 3's definitions ("holds", "upstream in `M`'s visit") and classification, §4.1 "Decided at the anchor", §4.4 "Feeds" for exact reuse, the V1 message, and §11 fixtures 34–36.

**Configuration.**
- `Config::default()` is `Config::rev8_3()`, the 8.3 wording taken literally. It is `rev8_2()` with `holds_rule` and `bypass_scope`:
  - a loop visit **holds** `M` when `M` is a member, or `M`'s computed scope is inside the loop (`Model::holds`);
  - `P` is **upstream in `M`'s visit** when `P` is in a loop whose visit holds `M` and is a required-skeleton ancestor of `M` (`Model::upstream_in_visit`, on the new `Model::req_anc`).
  - Step 3 then ranges over loops whose visit holds `M`, for both clauses. The bypass clause and §4.1's current-visit check (`DecidedCurrent::Ancestors`) both use "upstream in `M`'s visit".
  - A non-member's optional read of a member that is not upstream is now previous-visit too (`Model::held_not_upstream`). It is forced and stability-checked by the same two-pass compilation as the bypass reads.
  - `reuse_feeds_transitive` (8.2's reading of "feeds") is unchanged, and it is 8.3's wording.
- `Config::rev8_2()` is the previous default, unchanged. `tests/rev82_findings.rs` is pinned to it.
- `Config::rev8_3_refined()` adds `reuse_feeds_data`, this run's proposal for X1.

**Model-side fixes this run.**
- The U5 test (`find_undeliverable`) and the V1 refusal (`outer_previous`) now run after the scopes are computed. A forced read by a non-member gets its loop only once its scope is known. Before the fix, `side_reads_gate`'s read was wrongly `UndeliverableInput`.
- The U5 exemption for a forced read in its own visit now requires the producer to be upstream, so it no longer covers a first-clause read.
- The V1 message names the `initial`.

**New specimens.**
- `side_reads_gate`: a side branch in `e`'s visit optionally reads the gate's `q.disposition`. This exercises 8.3's first clause for a non-member.
- `reuse_data_gate` and `reuse_data_gate_varying` (X1).

**Tests.** `tests/rev83_findings.rs` (9 tests). The survey has 6 new rows and one new `rev8.2:` comparison row.

### 14.1 W1–W5 under revision 8.3

| # | Status | Evidence |
|---|---|---|
| W1 | **Resolved.** | Fixture 36 holds. §2.5's `coding_agent`, its nested and review-context variants, `nested_downstream_reader` and `mutual_readers` are accepted and explore clean. The guard still refuses an upstream producer that may be running: `bypass_mixed` gives `UndecidedOptionalInput`. H2 is still refused at the visit's admission (`UndecidedBackEdgeInput`), the check §4.1 now cites. |
| W2 | **Resolved.** | Fixture 34 holds. `bypass_side_reader` is classified `p→m[0]` in loop `e`, accepted and clean. `e#2:m` reads `e#1:p` or `e#2:p`. The `rev8.2:` row keeps `stale×3; other×3`. |
| W3 | **Resolved.** | Fixture 35 holds. `transitive_bypass` is classified `p→m[1]`, accepted and clean. |
| W4 | **Resolved as worded, but see X1.** | Fixture 33 holds. "Feeds" through `again` and `when` atoms is what the model already ran in 0.5d. |
| W5 | **Resolved.** | The V1 refusal reads "`… Declare oe.state with an initial and previous = og, and read that`". §4.1 calls itself a guard, which matches `bypass_mixed`: refused, and clean with the check skipped. |

**The literal reading against 0.5d's refinement.** `rev8_3()` equals `rev8_2_refined()` on 79 of the 80 specimens of every run, argument variants included: the same classification, the same forced reads and the same refusal codes (`literal_equals_the_0_5d_refinement`). The classification is stable everywhere. The one difference is `side_reads_gate`, built this run to exercise the part of 8.3 that 0.5d did not propose: step 3's first clause for non-members.
- Under 8.3 that read is previous-visit. It is accepted and explores clean: `e#1:s` gets nothing, and `e#n:s` gets `e#(n−1):q`.
- Under 8.2, and under `rev8_2_refined()`, the read is same-visit and refused (`UndecidedOptionalInput`). It exhibits the defect it was refused for: `stale×2; other×2`, where the walk reaches `q#(n−1)` through `e#n`.
- So 8.3's extension is right. Without it, a side branch's read of its loop's gate would be refused when it is deliverable.

### 14.2 New findings against revision 8.3

| # | Severity | Side | One line |
|---|---|---|---|
| X1 | Minor | plan | "A data read does not count" is wrong for a deterministic gate. Replayed artifacts lock the loop in exactly as a replayed outcome would. |

#### X1 (Minor): a data read feeds `again` too

**The plan's claim.** §4.4: "A data read does not count: the reader runs afresh on the replayed artifacts, unless it declares `reuse = "exact"` itself."

**Case:** `reuse_data_gate`, budget `job = 4`.
- `job` has `reuse = "exact"` and reads only `project.capture`, with no varying input.
- The gate `g` reads `job.out` and has outcomes `retry` and `done`. `again = g: retry`. Nothing names `job`'s outcome.

**Result.**
- 8.3 accepts it: `job` does not "feed" `again`, so the eligibility rule does not apply.
- Every `job` Activation in every terminal has the same inputs (`[External]`), so the engine replays `job#1` on every later visit. `job` never runs again, and the loop's only fresh work is `g` re-judging an artifact identical to the one it judged on visit 1.
- In the model, `g`'s outcome is free, so exploration still finds `done` and every property holds. The model cannot show the lock-in as a violation; it shows its cause, that `job`'s key never changes.
- In GIWRI, a gate is typically deterministic on its inputs: a test runner, a checker, a contract check. On byte-identical artifacts it returns `retry` again, every visit, until exhaustion. That is the failure the rule exists to prevent ("visit 1's `retry` would be replayed until exhaustion"), moved one data read away. It is `stateless_retry(true, false)`, which 8.3 refuses, with the decision moved from `job` to a gate reading `job`'s output.

**Answer to "can replayed artifacts lock a loop in when the reading gate has no reuse?"** Yes, whenever the gate is deterministic on its inputs. "Runs afresh" buys nothing in that case: a fresh run of a deterministic process on identical inputs is a replay. The argument holds only for a gate that is itself nondeterministic, such as an LLM reviewer, and the plan cannot assume that. The same argument already justifies the rule for a member that names itself in `again`: a deterministic `job` would also give the same result, yet that shape is refused.

**Which side is wrong.** The plan's data-read exclusion.

**Proposed.** "Feeds" means any dependency within the loop from the member to a producer named by `again`: `again` and `when` atoms, and data reads. The model runs this as `reuse_feeds_data` (`rev8_3_refined()`). It refuses `reuse_data_gate` and accepts it with `job.iteration.number`. On the other 79 specimens it changes no verdict.

#### Hunted, no defect

- **Non-member first clause** (`side_reads_gate`, above).
- **Verdicts against 8.2.** Across all 80 specimens, two change:
  - `side_reads_gate` goes from refused to accepted, correctly, as above;
  - `review_on_implement_work`, a refused §7 guardrail, gains one code. `escalate`'s optional read of the review Gather is now a bypassed read by a non-member in the loop's visit, and it is refused as `UndecidedBackEdgeInput` as well. It was refused before and still is.
- **Plan specimens and earlier §11 cases.** All 30 accepted cases, the 0.5d fixture forms included, stay accepted and explore clean under 8.3.

### 14.3 Regressions and soundness

- **Plan specimens.** None changes verdict.
- **Earlier presets.** Every 8.2 pin passes under `rev8_2()`, every 8.1 pin under `rev8_1()`, and every older preset reproduces.
- **Survey.** 156 rows. Of the 150 rows of the 0.5d run, 148 are identical in states, checker verdict and exploration result. Two changed: `W2 bypass by a non-member reader` went from `stale×3; other×3` to clean, which is 8.3's fix, and `review on implement.work` gained `UndecidedBackEdgeInput`, as above. 6 rows are new.
- **Soundness.** Every accepted 8.3 row explores clean. X1's row is clean too, and is recorded `Documented` because the defect is the replayed key, which exploration does not count as a violation.

### 14.4 Survey under revision 8.3 (new and changed rows)

| case | budgets | states | checker | exploration |
|---|---|---|---|---|
| W2 bypass by a non-member reader | [("e", 3)] | 548 | accept | clean |
| rev8.2: W2 bypass by a non-member reader | [("e", 3)] | 548 | accept | stale×3; other×3 |
| 8.3 side branch reads the gate (non-upstream member) | [("e", 3)] | 695 | accept | clean |
| rev8.2: side branch reads the gate | [("e", 3)] | 695 | UndecidedOptionalInput | stale×2; other×2 |
| X1 exact reuse fed through a data read | [("job", 4)] | 22 | accept | clean |
| X1 exact reuse fed through a data read (rev8_3_refined) | [("job", 4)] | 22 | ExactReuseWithoutVaryingInput | clean |
| X1 with iteration.number (rev8_3_refined) | [("job", 4)] | 22 | accept | clean |

### 14.5 Convergence

| Run | Revision verified | Findings | Major | Moderate | Minor | Editorial | Tests at end |
|---|---|---|---|---|---|---|---|
| 0.5 | 8 | U1–U5: 5 | 2 | 2 | 1 | 0 | 136 |
| 0.5b | 8.1 | V1–V4: 4 | 0 | 2 | 1 | 1 | 152 |
| 0.5d | 8.2 | W1–W5: 5 | 0 | 2 | 2 | 1 | 164 |
| 0.5f | 8.3 | X1: 1 | 0 | 0 | 1 | 0 | 173 |

**Reading the trend.**
- 8.3 resolves W1–W5. Its literal wording equals 0.5d's executable refinement on every earlier specimen. Its one extension beyond that refinement, the first clause for non-members, is verified correct on a new case.
- The only new finding is in exact reuse, a guard, not the resolution or admission core. No Moderate or Major finding remains open against the walk, the classification or the decided check.
- Round 4 should read §4.4 "Feeds" together with X1.

**Run.** 173 tests in 5 min 46 s of wall time, including the build. The survey takes 208 s. Peak RSS is 1.9 GB, up from 646 MB because `rev83_findings`' 80-specimen sweeps run alongside the survey.


---

## 15. Alternative: generic CAS slot projection (2026-11-09)

**Branch:** `spike/generic-cas-slot-projection`, derived from the unchanged owner-reference branch `spike/admission-reference-model` at `11681037727944136b128c9a57e6f8cc424a8df7`.

**Motivation:** The owner rejected recurrence-special `state.*` in favor of a general immutable CAS slot projection adapter. Revised authoring specimens reside on [`design/generic-cas-slot-projection-specimens`](https://github.com/cordillera-labs/giwri/tree/design/generic-cas-slot-projection-specimens), with a documented proof matrix in [the state-free specimen analysis](https://github.com/cordillera-labs/giwri/blob/design/generic-cas-slot-projection-specimens/agent-plans/2026-11-09-generic-cas-slot-projection-specimens.md).

**This is a candidate reference-model extension, not a new approved schema or an implemented CAS storage protocol.** The original tests and legacy authored-state fixtures remain available on the original spike branch for differential comparison.

### Authored-model delta

- `SummonDecl::project(name, from)` declares a **generic admission-phase** slot alias from an already-authoritative semantic value; the producer need not be a loop member.
- `SummonDecl::project_visits(name, first, previous)` declares an admission-phase alias whose source is chosen by the **owning** loop visit and parent path, not global "latest". On visit 1 use `first`; on visit n>1 require exactly the immediate prior visit's `previous` output. It fails closed if that output did not resolve. Only a genuine output slot may be the previous source.
- Consumers read both forms as normal `producer.slot`, **never** `producer.state.slot`. All `Source::State` references are absent from the new authored specimens.
- A projection has its own admission authority and source evidence. It does **not** imply that the owning command has run or succeeded. The fact-level spike represents the projection selection on the admitted Activation, preserving its exact source fact.
- Ordinary `path`/`stream` Waking outputs remain authoritative only on successful resolution. Inputs and stdout are never live pipes between Summons; their bytes must pass through the CAS in the eventual engine. The spike models only fact identities, not bytes or storage.
- Optional self-reads continue to use the existing bounded causal walk, including most recent older producer and explicitly recorded absence on the first visit. **Do not** apply the strict immediate-previous selector to them.
- A direct alias of a constant input does **not** count as guaranteed variation for `reuse = "exact"`.

### Differential and new cases

| Test in `tests/cas_projection.rs` | Expected proof |
| --- | --- |
| `review_loop_projection_matches_legacy_traces_for_success_exhaustion_and_failure` | Same terminal admissions, exact selected source facts, inputs, outcome and exhaustion across review budgets 1–2, with and without check failure |
| `nested_feature_projection_matches_original_parent_qualified_traces` | Same source histories and parent-qualified nested restart for the restricted two-feature-round model |
| `optional_self_reads_need_no_projection_or_state` | No recurrence-state or projection declaration for coding-agent and transcript first-visit absence / second-visit prior outputs |
| `direct_projection_is_available_before_command_settlement_and_survives_failure` | A consumer may be admitted while a projecting Summon's command is pending, using the already-authoritative source; later command failure does not retract that projection |
| `failed_immediate_previous_never_falls_back_to_an_older_cas_fact` | A failed fold on visit 2 cannot be bypassed by fold 1 to admit visit 3 |
| `constant_direct_projection_does_not_satisfy_exact_reuse_variation_guard` | Constant CAS aliases do not falsely satisfy the exact-reuse guard |
| `rejected_projection_shapes_fail_closed` | Reject visit selector without a loop, projected/ordinary output name collision, and `previous` naming a non-output source |

**Implementation approach:** The spike's compiled `StateC` and `Act.states` arrays are reused as *internal selected-admission-value storage* to allow direct trace comparison with revision 8.3/8.4; the generic projection is separately typed with `projection`/`direct` flags. A projected slot's normal `Source::Slot` is lowered to the selected-admission-value reference. This proves an alternative authored contract can reuse the existing causal/admission machinery; **it is not evidence that the production schema should reuse state-specific records or names**. A production codec should encode a normal projected slot and its independent admission authority, not a recurrence state cell.

**Critical semantics:** The standalone ref model requires terminal settlement for ordinary producers; a projected-slot-only frontier may additionally use a pending but already admitted producer. The candidate compiler/engine and abstract checker implement this distinction explicitly. For first/previous aliases, the projected `previous` path is resolved with an immediate prior visit lookup, rather than the ordinary causal walk that may skip missing intermediate occurrences.

### Verification status and limits

**Code and tests are committed, but compilation and test execution are not verified here.** The environment used for this update has no `cargo` or `rustc` and cannot contact GitHub to clone locally. Static source checks established balanced Rust delimiters and tracked the changed files; they are not a substitute for compilation or reference-model execution.

Run from `spikes/admission-model` on this branch:

```bash
CARGO_TARGET_DIR=$HOME/.cache/giwri-spike-target cargo test --test cas_projection
CARGO_TARGET_DIR=$HOME/.cache/giwri-spike-target cargo test
```

Remaining proof and production work:
1. Compile/test and fix any model/checker mismatches; compare the full existing 173-test baseline and the new alternatives.
2. Add explicit crash/resume and sibling-continuation differential cases for independent projection authority, plus a sound provenance encoding of a projected slot.
3. Verify real immutable CAS digest equality/deduplication and retrieval/materialization separately; the pure graph model has no actual CAS.
4. Decide whether `first/previous` is essential authoring syntax or can be a generic causal selector plus an exact predecessor constraint. Avoid widening optional-read semantics to do this.
5. Before production schema freeze, specify the durable admission/projection record boundary, idempotent replay, and its relation to `ActivationResolution` and failure outcomes.

**Architectural result (provisional):** No use case in the rewritten review, feature, self-read or transcript specimens inherently needs an ambient recurrence state namespace. Direct admission-phase projection exposes one genuinely generic extension, while immediately preceding visit selection remains a stricter contract than ordinary causal-latest optional input resolution.


---

## 16. Conditional outcome sets and negative eligibility across recurrence (2026-11-10)

**Branch:** `spike/conditional-eligibility-recurrence` on top of
`spike/generic-cas-slot-projection`.

**Corpus:** [`CONDITIONAL-EDGE-CASES.md`](CONDITIONAL-EDGE-CASES.md) describes
ten adversarial graph shapes. [`tests/conditional_recurrence.rs`](tests/conditional_recurrence.rs)
contains deterministic, occurrence-qualified witnesses; the associated
authored Rust graph builders are in `src/specimens.rs`.

### Extension

- **Engine disposition is singular** (`Disp` remains unchanged). Successful
  result specs can carry a finite, canonical set of **authored outcome
  labels**, including zero or several simultaneous labels. A failure has
  no authoritative outcome labels.
- Consumers retain **pull-based `when` predicates** on those labels.
  An OR over labels from the *same* producer is normalized to one
  `OutcomeAny` atom: it may enable a Summon only once, even if two or more
  labels hold. OR over independent producers remains subject to exclusive
  admission-alternative checks.
- A new model builder `require_if("security.report", "classify",
  "auth_changed")` expresses one **conditional required current-occurrence
  input**, not a general optional historical read. The classifier must have
  settled with disposition `resolved`. When the label is absent, the
  input pins `Absent` plus `GuardProof { classifier, selected:false }`.
  When present, the input requires the source's authoritative result from
  **this visit**; failed or pending selected work does not fall back.
- No synthetic `skipped` Activation, extra Waking, new engine disposition,
  mutable membership counter or push router is created. `GuardProof`
  captures the causal decision basis on the consuming admission record.
  The classifier is a required predecessor in the skeleton.
- A plain `opt` input intentionally retains the existing bounded
  causal-latest behavior. It may consume an older successful report if
  the author explicitly requests historical evidence.

### Edge cases addressed by committed tests

C1: three visits with security selected/successful, excluded, then
selected/failed; C2: all 2³ subsets of heterogeneous branches; C3:
changing M-of-N selection across iterations; C4: classifier failure versus
empty successful outcome set; C5: reset of inner-loop selection when an
outer visit changes; C6: one consumer ORing two labels that both hold must
admit exactly once. C1 additionally checks scheduler idempotence over a
cloned history. The static validation acceptance test covers the
conditional reference graphs, so a scheduler-only acceptance is
insufficient.

### Limitations and remaining proof requirements

**Do not treat this extension as validated until its tests execute.**
This session could edit the connected GitHub repository but could not
reach a local `cargo`/`rustc` installation or GitHub checkout network;
the Rust tests and 173-test baseline have not yet run here.

The model retains a singleton `outcome` field alongside the new
`outcomes: Vec<String>` solely for backwards-compatible differential
tests. A production representation should have **one** canonical outcome
set, not two competing fields.

The old cohort-counting helper expects one scalar member result; it is
not validated for a member with multiple simultaneous outcome labels.
The correct future rule is one member counted once when its label set
intersects the cohort's declared set. Do not count labels as members.

This candidate's `current_occurrence` resolves a producer at the
current or enclosing scope; cross-scope conditional fan-in from nested
expansion members needs separate exit/Gather closure. The combined
heterogeneous-branch plus dynamic expansion case (C9), durable
GuardProof encoding, crash/resume interleavings, and merged-lineage
conflict handling are **not** proven by the new tests. A negative guard
is authoritative only if its classifier result is present and verified.
Otherwise the join remains unadmitted.

The C1 and C5 witnesses are intentionally awkward to defeat any
implementation that looks for the "most recent value" without carrying
its exact scope and eligibility proof. They test a *reference semantic
contract*, not an already-landed 0.6 schema.

## 17. `input_conflicted` removed (2026-11-27)

Owner decision: overlapping input targets are a static rejection in
production (`overlapping_input_targets`), so no Activation can end
`input_conflicted`, and the disposition is gone from the product. The model
follows: `input_conflicted` leaves `DISPOSITION_NAMES`, the `Disp` enum, the
`conflicted()` builder, the `shards` specimen's alphabet, and the lifted
`checker::all_failures` set. `cohort_arith.rs` keeps its two tests of an
uncounted disposition below the stop's tolerance, with `abandoned` (stopped on
by nothing and counted by no outcome) in the role `input_conflicted` had.
Earlier sections that mention `input_conflicted` (§4 property 8, §10 S3) are
the record of what was checked then.

**Verdicts are unchanged.** The whole suite was recorded before and after
the edit: all 7,244 recorded cases have identical names, Rituals, `codes`, and
`refined` sets. Only the 42 `shards` recordings differ, and only in their
result alphabet (no `input_conflicted` member result).
`reference_model_expectations.toml` was regenerated from the new recording
(the old recording reproduces the committed file byte for byte); the change
is the four removed `input_conflicted` result blocks.
