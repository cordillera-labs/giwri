# Admission reference model: findings

**Spike:** `agent-plans/2026-11-07-admission-reference-model-spike.md`, authorized 2026-11-07.
**Specification modelled:** `agent-plans/2026-11-07-consumer-declared-admission.md`.
- §§1–6 record the first run, against revision 3.
- §7 records phase 0.2a, the re-run against revision 4.
- §8 records phase 0.2c, the verification of revision 5. Read it first.

**Model:** `spikes/admission-model/` is a throwaway, `std`-only crate with its own workspace. Run it with `CARGO_TARGET_DIR=$HOME/.cache/giwri-spike-target cargo test`, which takes about 110 seconds.

Each finding has a test in `tests/findings.rs` (F1–F11), `tests/rev4_findings.rs` (N1–N5 under revision 4), `tests/rev5_findings.rs` (N1–N5 resolved, N2's crash model, R1–R5), `tests/rev4_cases.rs` (§11 cases 17–25) or `tests/mutations.rs`.
- Every interpretation choice is a named field of `src/config.rs`.
- `Config::default()` is now the literal revision-5 reading. `Config::rev4()` is the second run's revision-4 reading, and `Config::rev3()` the first run's revision-3 reading. `Config::rev4_refined()` and `Config::rev5_refined()` add each run's proposed refinements.
- `tests/survey.rs` compares the checker with exhaustive exploration on every case and prints the table in §8.5.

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
