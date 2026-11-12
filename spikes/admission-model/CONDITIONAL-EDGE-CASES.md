# Conditional pull admission: adversarial graph corpus

**Status:** Executable Rust spike cases committed; reference-model acceptance and
test execution **unverified until the Rust suite runs**. These are proposed
architecture changes, not production 0.6 schema. The baseline reference
model is revision 8.3 with the X1 refinement; this branch is based on
`spike/generic-cas-slot-projection`.

## Rule under test

A Summon is not "skipped" by executing an empty Activation. It simply has no
Activation in a visit where its `when` is false. A completed classifier's
**set** of named outcomes establishes the authoritative selection basis.
Engine disposition is singular; failed or ambiguous classifiers have **no
authoritative negative selection**.

A conditional current-occurrence input has three effective states:
- **Undecided:** classifier has no authoritative resolved result. Wait.
- **Excluded:** classifier is resolved and named label absent. Pin `Absent`
  *with the exact classifier fact*; do not traverse older visits for its value.
- **Selected:** classifier is resolved and label present. Require an
  authoritative result **of this occurrence**. Pending/failed/missing output
  does not resolve the requirement and never falls back to older work.

The source `classifier` fact is a mandatory admission requirement. Its
selection is pinned in `Act.guards`, with both the source fact identity and
its boolean membership. It also participates in the causal predecessor
relation. This is a *fact derived from classification*, not a new
`skipped` disposition or a fictitious Activation.

An ordinary `optional` input continues using bounded causal-latest lookup
and may intentionally consume an older result. These two contracts are
different; neither is based on wall-clock arrival or ambient CAS searches.

## C1 — Previous-success / current-exclusion / current-failure

```text
round #1 → classify{auth} → security#1:resolved ────┐
           │                                       ├─→ join#1 → decide:again
           └───────────────────────────────────────┘

round #2 → classify{} ──────────────────────────────┬─→ join#2 → decide:again
                         security#2: NOT ADMITTED ──┘   (guarded input absent)
                                                       historical reader → security#1

round #3 → classify{auth} → security#3:execution_failed
           │                        ╳ no join #3, no fallback to security#1
           └────────────────────────┘
```

*Executable:* `three_visits_selected_excluded_selected_failure_never_reuses_stale_current_report`.

Decide waits for join. Round 3's failure is not treated as negative
eligibility, an empty output, or a reason to take security#1. The downstream
historical reader in round 2 is explicitly unguarded and **does** see the
most recent causal security report, proving the two read modes differ.
The test also checks scheduler fixpoint idempotence after cloning the
recorded state.

## C2 — Every subset of three heterogeneous branches

```text
                     ┌─ if auth_changed ─→ security ──┐
classify:{labels} ────┼─ if api_changed ──→ API ───────┼─→ join → decide
                     └─ if docs_changed ─→ Docs ──────┘
```

*Executable:* `all_eight_subsets_have_exact_selected_mandatory_inputs`.

Each of eight possible label sets is tested. The classifier always settles
before its downstream routes are eligible. When no labels are present, the
join is still admissible, with three explicit negative proofs. When all
three labels are present, the join waits until all three branch outputs
resolve. A source becoming present in a later visit cannot satisfy an
earlier consumer's committed input set.

## C3 — Changing M/N within recurrence

```text
visit #1: {auth, docs} → security#1 + docs#1 → join#1
visit #2: {api}        → api#2               → join#2
```

*Executable:* `changing_subsets_per_round_requires_this_rounds_reports`.

No branch identity carries across the boundary, even when the same producer
name appeared earlier. The join's selected inputs are visit-qualified.

## C4 — Classifier failure versus an empty outcome set

```text
classify:resolved, outcomes={} → selected population is empty → join
classify:execution_failed      → population undecided → no join
```

*Executable:* `failure_of_classifier_is_not_authoritative_empty_selection`.

This is why an engine-defined failure disposition is not an authored
outcome. No false `skipped` or `selected=false` facts may arise from a
failed classifier.

## C5 — Nested recurrence scope reset

```text
outer#1
    inner#1 → classify{auth} → security#1 → join
    inner#2 → classify{}                → join
    inner:exit → outer_decide:more
outer#2
    inner#1 → classify{}                → join
                    ↑ must NOT see outer#1/inner#1 security
```

*Executable:* `inner_loop_eligibility_resets_when_outer_visit_changes`.

The negative selection proof is tied to `outer#2/inner#1`'s classifier.
Even the same inner ordinal across different outer visits cannot be
interchanged. This is the crucial parent-qualified identity test.

## C6 — Two labels enable one consumer, once

```text
classify:resolved {auth_changed, api_changed}
           │                 │
           └──── (OR) ───────┘ → deep_review  (one Activation)
```

*Executable:* `overlapping_same_classifier_outcomes_do_not_double_admit_one_consumer`.

A single `when.any` whose alternatives are outcome labels of the **same
classifier** is normalized to one `OutcomeAny` atom, checked against that
one completed outcome set. Thus multiple true labels never produce
competing admissions. The old exclusivity rule continues to reject
overlapping alternatives from independent producer facts where arrival
order can change the selected admission.

## C7 — A selected branch fails, with no earlier successful fallback

Covered by C1's round 3. An author who wants to handle a selected failure
must explicitly read that branch's current-occurrence **disposition** in a
separate failure-handling contract; the engine cannot silently substitute
an artifact from an earlier visit.

## C8 — Selected branch still running while other branches finish

Covered by C2: the join must not admit while even one selected branch lacks
a completed authoritative output, regardless of how many other branch
results arrived. This is a **conditional required** input, not
`optional = true`, and it does not require a mutable membership counter.

## C9 — Independent dynamic population (deferred; existing contract)

The current 0.6 plan's Expansion/Gather fixes population size when the site
is admitted. The conditional finite-branch primitive does **not** replace
Expansion/Gather. A classifier producing an arbitrary task collection still
needs the established finite collection, expansion member identities,
Gather completion and cohort outcome semantics. Conditional selection of
individual *heterogeneous* Summons and dynamic expansion are distinct
forms of membership closure.

**Missing combined specimen:** one conditional branch itself expands into
a variable finite population while another branch is statically gated, and
a join waits for both only when selected. That requires integrating the
closure proof with Gather, and is not implemented in this spike.

## C10 — Crash/recovery and durable proofs (partially modelled)

The C1 test replays the scheduler step on a cloned fact state and asserts
it cannot produce additional admissions. Full crash/resume interleavings
with held Wakings, lineage merges, and a durable `ResolvedInputSet` encoding
for `GuardProof` remain separate proof obligations; this spike has no CAS
implementation or 0.6 persistence migration.

## Static model / eligibility invariants

1. **No negative inference from mere absence:** only settled successful
   classifier facts establish `selected=false`.
2. **No prior-visit substitution:** selected guarded sources resolve from the
   occurrence qualified by the consumer's visit path.
3. **No phantom Activation:** not selected means no Waking, no attempt,
   no new engine disposition and no spurious work/reuse accounting.
4. **No timing-dependent join:** the join is eligible only after the classifier
   and the complete selected subset have settled under their own contracts.
5. **Separate historical lookup:** an unguarded optional source may still
   reach the latest older causal producer.
6. **Outcome membership is a set:** one completed result may satisfy several
   downstream guards, with no duplicate admission for same-producer OR.
7. **Convergent proof identity:** selected and excluded proof facts are tied
   to exact classifier identities, not task completion order.
8. **Bounded recurrence:** the original loop forest, scope path, budget and
   exhaustion constraints remain in force.

## Implementation boundary

This branch extends the throwaway Rust reference model, not the production
executor. `ResultSpec` retains its legacy singleton outcome field to compare
the original 173 tests, alongside `outcomes: Vec<String>` in new specimens.
Its `has_outcome` predicate treats both as one logical authored set.

The existing cohort-counting algorithm still has a scalar member-result
representation; **multi-label cohort members are not verified here**. A
future extension must count each member once when its outcome set intersects
a cohort label set. The current conditional-fan-in specimens have no cohort
member with multiple labels. Do not silently treat the number of labels as
the cohort population.

Similarly, `when.any` is collapsed only for same-classifier outcome atoms.
Arbitrary OR conditions on independent facts still need the existing
reachable-state exclusivity proof or an explicit deterministic join
contract. Ordinary optional inputs are **not** silently reinterpreted as
current-occurrence conditional inputs.

### Run

```bash
CARGO_TARGET_DIR="$HOME/.cache/giwri-spike-target" \
  cargo test --manifest-path spikes/admission-model/Cargo.toml \
  --test conditional_recurrence -- --nocapture

CARGO_TARGET_DIR="$HOME/.cache/giwri-spike-target" \
  cargo test --manifest-path spikes/admission-model/Cargo.toml
```

Until these tests run, their checked-in expectations are **requirements**,
not measured evidence of a passing reference model.


---

## Follow-up architecture-freeze specimens (PR #159, 2026-11-12)

These are new executable candidates **on `spike/conditional-freeze-edge-cases`**.
They do not inherit PR #157's green status until this branch's own
`admission-spike.yml` job passes. The follow-up is grounded in
[the proposed 0.6 conditional-record contract](https://github.com/cordillera-labs/giwri/blob/docs/conditional-outcomes-causal-eligibility/docs/conditional-admission-record-freeze.md).

### C11 — Multi-label cohort member counting and stop thresholds

A resolved member may simultaneously hold
`{auth_changed, api_changed}`. The count criterion
`at-least 2 of [auth_changed, api_changed]` is **false** for that one
member, even though two labels match. It is true when **two distinct
members** each match at least one label. The same one-vote rule applies
to `stop-on`. The checker must classify *sets* of labels, not one
concatenated string, and count complete member occurrences.

New `tests/multilabel_cohorts.rs` includes one/two-member cases,
fail-fast tolerance and symmetry-reduced completion-order exploration.
The original scalar evaluator remains available to run legacy fixtures
without changing their expected observations.

### C12 — One classifier chooses static and/or Expansion/Gather branch

```text
                        [map_changed]  prepare_collection -> tasks
                      /                                 |    |
classify {labels} ----+                                  +-> task[0..n] -> Gather
                      \                                          |
                        [static_changed] -> static_review         |
                                        \                      /
                                         +------ join <-------+
```

The selected set may be none, mapped only, static only, or both. Mapped
population may be zero or two. A selected Gather only supplies
`population` after its site establishes authoritative membership and
the selected mapped members are terminal. Excluded Gather input is
explicitly absent, not a historical read. The test uses the existing
Expansion/Gather population engine rather than a hand-coded counter.

New tests in `tests/conditional_recurrence.rs`:
`conditional_static_and_mapped_gather_form_exact_selected_population`,
`selected_gather_cannot_be_replaced_while_members_are_pending`,
`mixed_conditional_population_is_statically_valid`, and
`mapped_failure_remains_a_member_of_selected_gather_population`.
The latter checks that Gather with no member-count outcome predicate
records its **complete terminal population**, including a failed mapped
member. That makes the population inspectable without asserting that
all members succeeded; an author who requires success must declare
the appropriate cohort predicate.

### C13 — Mixed Gather join across recurrence

```text
round#1 classify{map, static}
  tasks population=0 -> Gather#1 + static_review#1 -> join#1
round#2 classify{}
  tasks/Gather#2 never admitted; static_review#2 never admitted
  join#2 must pin (Absent, Absent), NOT (Gather#1, static_review#1)
```

The nested/parent-qualified visit scope is the fence, not the producer
name or the content digest. New tests are
`mixed_conditional_gather_cannot_leak_from_previous_round`
and `mixed_gather_recurrence_is_statically_admissible`.

### C14 — Successful zero/multiple matching selectors and unioned slots

```text
exit=0, value predicates matched={} -> resolved outcomes={}
exit=0, value predicates matched={auth,api} -> resolved outcomes={auth,api}
exit=2, exit predicates matched={changed,review} -> resolved outcomes={changed,review}
exit=3, exit predicates matched={} -> execution_failed, no outcome set
selected required slot missing -> contract_failed, no outcome set
```

Selectors may only read unconditionally required common slots; all
selected labels contribute their required slot sets, whose union must
validate. New `src/classification.rs` is deliberately independent of
the current physical Waking/JSON adapters. It checks structural
contract compatibility before any outcome-bearing substitution and
treats unordered selector/slot declaration order canonically.

New `tests/outcome_classification.rs` exercises these cases, changed
selectors with identical observed values, failed selector inputs and
forged reuse witnesses. Physical record evidence is **not** proved.

### C15 — Prove absence, do not merely assume it

```text
classify#2:resolved, auth=false
  -> join#2 input security = Absent
     proof = (classify#2, false)

Attacks:
  classifier proof changed to classify#1
  selected boolean changed to true
  absent input replaced with security#1
  classifier authoritative fact removed
  classifier fact altered to a different result
```

The new `Engine::verify_guard_proofs` verifies the classifier's
resolved disposition, named-label membership, complete parent-visit
scope, selected source's settled slot, and the pinned absent/value
choice without creating a skipped Activation. The follow-up test
`negative_eligibility_proof_survives_restart_and_rejects_forgery`
includes idempotent scheduler replay and five forged-record mutations.

**Not established by this fact-level verifier:** RecordRegistry atomic
grouping, CAS Preserve/Record ordering, separate sibling continuation
cuts, canonical bytes, or actual recovery from disk. Those remain
explicit conformance tests of the production 0.6 record implementation.

### No silent freeze

Green reference-model CI on this branch can settle the *abstract*
C11–C15 execution contracts. It cannot establish real 0.6 authored
TOML spelling, binary terminal classification, or crash-safe persisted
admission. The candidate record contract enumerates the mandatory
additional real-binary and authority-record tests before schema freeze.
