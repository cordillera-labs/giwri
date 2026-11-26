# Plan: Set-valued cohort outcomes and typed member-result criteria

**Date:** 2026-11-26
**Status:** Not Started
**Scope:** Amends §4.7–§4.9 of `2026-11-07-consumer-declared-admission.md` so that cohort gates (concurrency groups and Gathers) follow the same outcome model as a Summon after the 2026-11-12/13 classifier amendment: one disposition per occurrence plus a *set* of authored outcome labels. Cohort outcomes may overlap, no declared outcome holding resolves with an empty set, and member-result criteria distinguish engine dispositions from authored labels by type. Changes the reference model first, then the plan, grammar, validator, runtime selection, `GroupResult`, and the topology diagnostics.
**Consumes:** `docs/conditional-outcomes-and-causal-eligibility.md` (set-valued Summon outcomes; cohorts "continue to have separately validated selection/coverage rules", which this plan revises), `docs/conditional-admission-record-freeze.md` (unclaimed exit 0 resolves with an empty set), plan §4.7 (count outcomes), §4.8 (groups, fail-fast determinism), §4.9 (Gathers), §7.3 (coverage).
**Unblocks:** cohort outcomes that separate "the members crashed" from "the members voted no" (e.g. accept / reject / broken), loops and retries that key on a crash outcome, and the deferred typed-discriminator schema-freeze item in §4.7.
**Does not implement:** early cohort decisions (§12 Q6 stays deferred), a "fraction of resolved members" denominator, weighted or per-member rules (still a gate Summon over a Gather), runtime Expansion/Gather (still refused by the 0.6 scheduler), or any change to member (Summon) classification.

## 1. Motivation

A Gather or group today must select **exactly one** outcome. Its result body is `{ outcome, n }`, validation refuses outcomes that can hold together, and a tally that matches no outcome settles `contract_failed` (`group_outcome_unmatched` / `gather_outcome_unmatched`). Three consequences surfaced in review on 2026-11-26:

1. **A crash cannot be told apart from a "no".** Under exclusivity, an author cannot add `broken = { any = execution_failed }` beside `accept = { at-least = "75%", of = "yes" }` / `reject = { fewer-than = "75%", of = "yes" }`, because `broken` overlaps `reject`, and the vocabulary has no conjunction to write "no crashes and fewer than 75% yes". A crashed voter is forced to count as a rejection. That is right for a code review and wrong for flaky test shards, and it leaves loops and retries with no crash outcome to key on.
2. **Labels and dispositions share one namespace.** §4.7 requires them to be "typed, disjoint condition classes", but leaves the TOML discriminator to schema freeze; production stores a member result as `BTreeSet<Name>` (`crates/giwri-ritual/src/cohort_validation.rs:10`), so `of = "execution_failed"` cannot distinguish an engine crash from an authored label with that spelling. `stop-on` has the same ambiguity.
3. **Vacuous approval.** At n = 0, `all = "yes"` (sugar for `at-least "100%"`) holds because 0 ≥ 0, so "a zero-review Gather counts as approved" (plan §9, comprehension notes). Precedence for `"empty"` hides it only when the author declared `"empty"`.

A Summon already escaped the same constraints in the 2026-11-12/13 amendment: overlapping labels are accepted, and an unclaimed exit 0 resolves with an empty label set. This plan brings cohorts in line.

## 2. Owner decisions (2026-11-26)

1. **Typed disposition criteria.** Member-result criteria name authored labels and engine dispositions with distinct spellings.
2. **Set-valued cohort outcomes.** A resolved cohort occurrence reports every declared outcome that holds. Overlap is accepted; the exclusivity refusal for cohorts is withdrawn.
3. **No outcome holding is not a failure.** The cohort resolves with an empty outcome set, and consumers waiting on any of its labels are proven excluded. This parallels an unclaimed exit 0.
4. **Percentage forms at n = 0.** `at-least "P%"` is **false** at n = 0 (it implies at least one member), and `fewer-than "P%"` is **true** (the rejection path fires). They remain exact complements at every n.
5. **The n = 0 form is renamed `"vacuous"`** (it was `"empty"`) and kept as the typed way to detect a cohort with no members. It holds **alongside** other outcomes instead of taking precedence. The rename keeps "empty" for one meaning only: an empty outcome set (decision 3).
6. **Trivial thresholds are refused.** `at-least 0`, `at-least "0%"`, `fewer-than 0` and `fewer-than "0%"` say nothing a plain dependency does not: a consumer that should run whenever the cohort finishes simply depends on it with no outcome condition.
7. **Disposition names are reserved.** No outcome, on a Summon or a cohort, may be named with a disposition spelling (`resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, `publish_ambiguous`, `abandoned`, `skipped`, `cancelled`). The list is derived from the domain `Disposition` enum, not written a second time. Today only the cohort analyzer refuses such a name, and only on a cohort member (`consumer_cohort_assembly.rs`, `a_member_outcome_spelled_like_a_disposition_is_refused`); this moves the rule to every Summon and cohort. A bare name in a criterion is therefore always an authored label, and a disposition spelling there is refused with a hint to write `{ disposition = … }`.
8. **Cancellation recovery goes through the group's outcome.** A consumer recovers from a fail-fast stop with `when = { producer = <group>, outcome = <label of "stopped"> }`. Consumers still may not key on an individual member's `cancelled` (§4.8), because which members are cancelled depends on timing and admission must not. `{ disposition = "cancelled" }` is refused inside count criteria and `stop-on`, where it can never hold: members are cancelled only after a stop, after which count forms are not evaluated and the stop has already fired.

## 3. Semantics

### 3.1 Member results and criteria

Each member occurrence still contributes one **member result**, after its own retries:

- a resolved member: disposition `resolved` plus its (possibly empty) set of authored labels;
- any other member: exactly one engine disposition (`execution_failed`, `contract_failed`, `input_conflicted`, `publish_ambiguous`, `cancelled`).

A **criterion** is a set of typed atoms. A member satisfies it when any atom matches:

| Atom | Spelling | Matches |
| --- | --- | --- |
| authored label | `"yes"` | the member resolved and its label set contains `yes` |
| disposition | `{ disposition = "execution_failed" }` | the member's single disposition is `execution_failed` |

`of`, `all`, `any` and `stop-on` take one atom or a list mixing both kinds:

```toml
outcomes.accept = { at-least = "75%", of = "yes" }
outcomes.reject = { fewer-than = "75%", of = "yes" }
outcomes.broken = { any = { disposition = ["execution_failed", "contract_failed"] } }
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }] }
```

The disposition spelling matches the existing `when` predicate form (`{ producer = "b", disposition = "contract_failed" }`). A member is counted at most once per criterion, however many of its labels match. `{ disposition = "resolved" }` counts resolved members regardless of their labels. Because disposition spellings are reserved (decision 7), a bare name is always an authored label; a bare disposition spelling is refused with a hint. Validation also gains a refusal for a bare label in a criterion that no member can produce (none exists today).

### 3.2 Outcome forms

| Form | Holds when (n = frozen membership, count = members satisfying the criterion) |
| --- | --- |
| `{ at-least = N, of = … }` | count ≥ N (N ≥ 1) |
| `{ at-least = "P%", of = … }` | **n > 0** and count ≥ P·n/100 (P > 0) |
| `{ fewer-than = N, of = … }` | count < N (N ≥ 1) |
| `{ fewer-than = "P%", of = … }` | **n = 0** or count < P·n/100 (P > 0) |
| `{ all = … }` | sugar for `at-least "100%"`: false at n = 0 |
| `{ any = … }` | sugar for `at-least 1` |
| `"vacuous"` | n = 0 (renamed from `"empty"`) |
| `"stopped"` | the group's fail-fast stop fired (groups only) |

`at-least` and `fewer-than` with the same threshold and criterion remain exact complements for every n, including 0. Arithmetic stays exact and rational.

### 3.3 Selection

A cohort occurrence settles once every member has its final record (unchanged). Then:

- **If a stop fired:** the outcome set is `{stopped}` if `"stopped"` is declared, otherwise empty. Count forms are not evaluated, because cancelled members have no result; this is the existing "count forms only over complete results" rule, so §4.8's determinism argument is unchanged.
- **Otherwise:** the outcome set is every declared count form that holds, plus `"vacuous"` when n = 0 and it is declared.

The occurrence's disposition is `resolved` in both cases, including when the set is empty. `group_outcome_unmatched` and `gather_outcome_unmatched` are retired (they exist only on this branch, not on `main`).

Worked example, the votes Gather above:

| Members | Outcome set |
| --- | --- |
| 4 × `yes` | `{accept}` |
| 3 × `yes`, 1 × `no` | `{accept}` |
| 2 × `yes`, 1 × `no`, 1 × `execution_failed` | `{reject, broken}` |
| 3 × `yes`, 1 × `execution_failed` | `{accept, broken}` |
| n = 0, `"vacuous"` declared | `{reject, vacuous}` |

### 3.4 Consumers

Cohort labels are read exactly like a Summon's: `when = { producer = "votes", outcome = "broken" }` tests membership, and `any` over several labels of the same cohort occurrence is one atomic predicate, so overlapping labels enable a consumer once. A cohort whose set lacks a label is a proven exclusion for consumers of that label, as for a Summon. `<cohort>.disposition` delivers `{ outcomes, n }`, with `outcomes` sorted.

The timing-dependent-read rule of §4.8 is unchanged: member artifacts may be read non-optionally only under an alternative that implies every member resolved with the named label (`all`); under `"stopped"`, threshold, `any`, or disposition outcomes they must be optional.

### 3.5 Validation and coverage

- **Exclusivity is no longer refused** for cohort outcomes. The reachable-state analysis derives the cohort's result alphabet as the set of reachable *outcome sets* over every feasible n and member-result distribution, exactly as it derives a Summon's label-set alphabet; consumer exclusivity and anchor checks then apply to cohort labels as they do to Summon labels.
- **Trivial thresholds** (decision 6) are refused with a message pointing at a plain dependency.
- **Coverage stays reported, not refused** (§7.3), and becomes advisory in the same sense as a Summon's unclaimed exit 0:
  - `cohort_coverage_gap` names a member-result distribution whose outcome set is empty, now described as "no declared outcome holds, so the cohort resolves with no label";
  - `cohort_uncounted_result` is reported only when a gap exists, and reworded ("a member ending `X` is named by no outcome or `stop-on`, so it only ever counts as a non-match");
  - the "outcome holds vacuously at n = 0" report is removed: percentage `at-least` no longer holds vacuously, and `"vacuous"` is the explicit form.

### 3.6 Records

- `GroupResult` (new on this branch, not frozen): `outcome: Option<Name>` becomes `outcomes: Vec<Name>` (sorted, distinct), with a family schema bump. No `CANONICAL_RECORD_SCHEMA` change.
- The schema-2 Gather resolution (not yet implemented, §4.9) records `outcomes` the same way.
- Recovery and `why` read the set; reclamation is unaffected (the body names records, not payloads).

## 4. Interactions checked

- **Fail-fast determinism (§4.8).** Unchanged: a stop still forces `{stopped}` or the empty set, and count forms are evaluated only over complete results.
- **Tolerance.** `tolerate` keeps `exceeded` (count > N or count > P·n/100); it is not a count outcome and is unaffected by the n = 0 rule.
- **§12 Q6, early decisions.** Set semantics make early decisions harder (every declared form must be final, not just one), which is consistent with leaving Q6 deferred.
- **Reference-model stop/empty precedence discrepancy** (the n = 0 form, now `"vacuous"`; decision log, "the reference model chooses the first of multiple `stopped` or `empty` outcomes"): dissolves, since nothing is chosen.

## 5. Implementation checklist

### Phase 1 — Tests first (red)

- [ ] 1.1 Reference model: specimens for the votes Gather (every row of §3.3), a fail-fast group whose stop yields `{stopped}` and one with `"stopped"` undeclared yielding the empty set, n = 0 with and without `"vacuous"`, a loop whose `again` keys on `broken` to retry the fan-out, and a consumer of a label absent from the set being proven excluded.
- [ ] 1.2 Reference model: arithmetic tests that `at-least "P%"` is false and `fewer-than "P%"` true at n = 0, and that they stay exact complements for n in 0..=200 and assorted P.
- [ ] 1.3 Grammar: typed atoms in `of`, `all`, `any`, `stop-on` (single, list, mixed); refusal of unknown disposition names inside `{ disposition = … }`; refusal of trivial thresholds with their location; refusal of every disposition spelling as a declared outcome name (Summon and cohort) and as a bare criterion name; refusal of `{ disposition = "cancelled" }` in count criteria and `stop-on`; `"vacuous"` parsed, and the old `"empty"` spelling refused with a hint naming `"vacuous"` (0.6 is unfrozen, so no alias is kept).
- [ ] 1.4 Ritual validation: overlapping cohort outcomes accepted; a consumer of an overlapping pair admitted once; the reworded coverage diagnostics (gap present / absent); `cohort_uncounted_result` suppressed when no gap.
- [ ] 1.5 Engine/CLI: a real run of a static group producing a two-label set, a run producing the empty set and excluding its consumer, `GroupResult` schema-2 round trip and refusal of an unsorted or duplicated set, and resume of a settled cohort with a multi-label result.

- [ ] 1.6 Existing tests this plan deliberately changes, each to be rewritten to the new rule rather than deleted: `graph_rejects_overlapping_static_group_outcomes` (overlap becomes legal; its `at-least=0` becomes a trivial-threshold refusal) and `a_member_outcome_spelled_like_a_disposition_is_refused` (generalized from cohort members to every Summon). A census against the base must list every other changed test.

### Phase 2 — Reference model

- [ ] 2.1 Change `Threshold::at_least` / complement at n = 0, cohort evaluation to return a set, typed atoms, and the trivial-threshold refusal, and the `"empty"` → `"vacuous"` rename; re-record `reference_model_expectations.toml`.

### Phase 3 — Normative documents

- [ ] 3.1 Amend the admission plan §4.7–§4.9, §7.3 and the §2.4 examples; record the decisions in the decision log; update `docs/conditional-outcomes-and-causal-eligibility.md` (remove the "separately validated selection" carve-out) and `docs/authored-surface-schema.md`.

### Phase 4 — Grammar, domain, validation

- [ ] 4.1 Typed criterion atoms in `giwri-grammar`; `CountThreshold` n = 0 rule in `giwri-domain`.
- [ ] 4.2 `cohort_validation` and reachability: outcome-set alphabets, overlap accepted, trivial thresholds refused, diagnostics reworded.

### Phase 5 — Engine and records

- [ ] 5.1 Runtime cohort selection returns the set; `GroupResult` schema 2; retire the two unmatched detail codes; `why`/recovery read the set.

### Phase 6 — Topology

- [ ] 6.1 Topology documents and goldens: cohort claims per label, reworded diagnostics.

### Phase 7 — Validation

- [ ] 7.1 Architecture/rules checks, `cargo fmt --all --check`, pedantic Clippy with warnings denied (toolchain 1.100.0), the workspace test suite, `scripts/duplication.sh`, the reference-model differential test, and `scripts/coverage.sh` (toolchain 1.99.1); fix failures.

## 6. Open questions

None outstanding. The two raised in the first draft were answered on 2026-11-26 (decisions 7 and 8).
