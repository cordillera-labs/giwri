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
