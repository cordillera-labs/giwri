# Conditional outcome sets and causal eligibility (planned 0.6)

**Status:** Architecture amendment, supported by a passing **fact-level** reference-model spike; **not** an implemented 0.6 runtime contract or a persistence-schema freeze.

**Evidence:** [conditional eligibility and recurrence spike](https://github.com/cordillera-labs/giwri/blob/spike/conditional-eligibility-recurrence/spikes/admission-model/CONDITIONAL-EDGE-CASES.md) on `spike/conditional-eligibility-recurrence`, [PR #157](https://github.com/cordillera-labs/giwri/pull/157), with the reference-model workflow green on 2026-11-12. The experimental reference model and these architecture documents are consolidated in PR #157; neither is a production 0.6 implementation nor a frozen persistence schema. The existing [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) remains the implementation roadmap, amended by the rules here.

## 1. Distinguish execution from meaning

**Disposition is an engine-defined, singular terminal fact. Outcomes are ritual-authored semantic labels forming a set.** They answer different questions:

- A terminal **disposition** describes what GIWRI knows happened to an Activation: `resolved`, `execution_failed`, `contract_failed`, `input_conflicted`, or another disposition legal for the producer kind. A record carries **one** disposition, not several.
- On an authoritative **resolved** Activation, the engine records a finite, canonical **set of named outcomes** derived from the pinned Ritual's declared contract and the completed result. Multiple labels may hold; the empty set is valid where the completed result contract permits it. They are not competing choices or execution dispositions.
- A failed, conflicted, pending, or never-admitted Activation supplies **no authoritative outcome set**. In particular, classifier failure is *not* `outcomes = {}`.
- An Activation resolved by **exact reuse** gets a current-run resolution with the same authoritative outcomes as the compatible source, pinned to the current causal position and subject to verified reuse-contract compatibility. A reused resolved result is not a new physical Waking.
- Outcome labels name **semantic facts** known to the Ritual author. They do not imbue the scheduler with knowledge of agents, evaluators, reviewers, compilers, or any other application role.

Conceptual successful result (not a promised record encoding):

```json
{
  "disposition": "resolved",
  "outcomes": ["api_changed", "auth_changed", "docs_changed"],
  "slots": {"flags": "<immutable json reference>"}
}
```

Labels are unordered; canonical serialization must sort/deduplicate them rather than use arrival order. Terminal disposition detail and source WakingResult evidence remain separate. Historical singular `outcome` records must retain their original interpretation through versioned decoding.

**Selector-compatibility boundary.** The previous 0.6 proposal required *exactly one* matching exit/value selector, treated no matching value outcome as `outcome_unmatched`, and required pairwise disjoint selectors. The revised semantic target is **set-valued classification**: every applicable declared label is reported, not arbitrated to one. However, the old exit-code-success, required-slot, and no-match `contract_failed` rules cannot simply be deleted without testing their interaction with successful empty sets, outcome-specific slots, and claimed nonzero exits. Exact terminal classifier behavior and grammar for these combinations require a focused reference-model and real-binary conformance pass **before** freezing the new authored schema. Do not silently treat an unclaimed failed process as successful merely because an empty set is legal for an otherwise resolved result.

## 2. Pull-based conditional control

**A Summon never names its successors.** Each consumer declares the facts and semantic conditions it requires; the scheduler derives eligibility from authoritative records and the pinned Ritual revision. A classifier may complete with `{auth_changed, api_changed}`; independent consumers testing either label may become eligible in the same traversal.

Illustrative semantics, *not finalized TOML syntax*:

```toml
[ritual.summon.security]
when = { producer = "classify", outcome = "auth_changed" }

[ritual.summon.api_review]
when = { producer = "classify", outcome = "api_changed" }
```

For `when = any` of several labels **of the same classifier occurrence**, evaluate membership as one atomic predicate over that authoritative set. Overlapping true labels do **not** create competing admissions or extra Activations. The spike normalizes this case to one `OutcomeAny` atom. Other overlapping `when` alternatives based on independent producers may depend on which settles first; the existing reachable-state exclusivity/anchor checks continue to apply until a separately validated deterministic rule supersedes them.

One Summon admits at most once per declared scope occurrence. Parallel fan-out is the consequence of independently true *consumer* predicates, not a producer-side dispatch action.

## 3. Current-occurrence conditional inputs

Ordinary optional causal-latest reads and **conditionally required current-occurrence** reads are distinct contracts. A conditional input declares:

1. the source value/disposition it needs if selected;
2. the particular classifier producer and named label determining selection; and
3. that this selection and value are evaluated in the *consumer's occurrence*, not by looking for any earlier result with the same producer name.

The reference-model builder `require_if("security.report", "classify", "auth_changed")` demonstrates the behavior. This is **spike syntax only**, not the final Ritual TOML spelling.

For a reader `J` in occurrence/visit `v`, classifier `C_v` and source `P_v`:

| Classifier and branch state | Current-occurrence input |
| --- | --- |
| `C_v` has not authoritatively resolved | Undecided; do not admit `J` |
| `C_v` failed or conflicted | No negative eligibility proof; do not treat as empty selection |
| `C_v` resolved and the label is absent | **Proven excluded**; pin `Absent` with the exact `C_v` basis |
| `C_v` resolved, label present, `P_v` pending | Selected requirement remains pending; wait |
| `C_v` resolved, label present, `P_v` resolved with required slot | Pin the exact current `P_v` value and its source |
| `C_v` resolved, label present, `P_v` failed or lacks the slot | The selected value is unsatisfied; no older substitution; explicit authored failure handling if desired |

Non-selection is **not** an Activation disposition and creates no fictitious `skipped` Activation or Waking. It is a provable negative eligibility decision based on the classifier's immutable fact and the pinned Ritual contract.

**The causal walk must not cross a proven exclusion boundary.** For a current-occurrence guarded input, failure or non-admission of `P_v` never falls back to `P_(v-1)`. By contrast, an explicitly ordinary optional/historical input may intentionally use the bounded causal-latest walk and find an earlier producer when that is the declared source contract. Do not globally change the existing historical lookup rule to fix conditional joins.

## 4. Recurrence and joins

Suppose `security` is selected in visit 1, excluded in visit 2, and selected but fails in visit 3:

```text
visit 1: classify{auth_changed} -> security#1: resolved -> join#1: report#1
visit 2: classify{}           -> security#2: not admitted -> join#2: absent
visit 3: classify{auth_changed} -> security#3: failed    -> join#3: blocked
```

`join#2` must never consume `security#1` under a current-occurrence guarded input. `join#3` cannot substitute `security#1` for a failed selected producer. A separately authored historical reader may still observe `security#1`, subject to the ordinary round boundary.

A completed classifier fixes the **selected subset** of heterogeneous branches for that occurrence. A join requires exactly the selected branches and treats all others as proven absent. Thus a 0-of-3 selection may immediately join after classification, a 2-of-3 selection awaits two successful sources, and 3-of-3 awaits all three. No mutable per-branch push router or implicit `skipped` records are needed.

For nested loops, the classifier/selection identity includes the **whole parent-qualified visit path**: `outer#2/inner#1` is not `outer#1/inner#1`. Values from the earlier outer visit cannot leak into the current inner visit through a guarded read.

**Population boundary:** The selected subset of statically named heterogeneous Summons is not the same as a dynamically mapped collection. Expansion/Gather remains the source of frozen mapped membership and completion facts. One branch containing an Expansion and another containing an ordinary conditional Summon must be tested together before this contract is extended to mixed-population joins.

## 5. Evidence, recovery, and identity

A consumer's `AdmissionDecision` and `ResolvedInputSet` must reconstruct:

- the exact per-scope occurrence and pinned Ritual revision;
- each conditional source and its authored selection predicate;
- the exact settled classifier fact (including lineage/continuation context) that proved label membership or non-membership;
- the resulting selected source identity and immutable value, or the explicit `Absent` backed by a negative eligibility proof;
- whether ordinary historical causal-latest lookup, rather than current-occurrence binding, was intentionally requested.

The spike stores `GuardProof { classifier, selected }` on its *consuming admission* and places that classifier fact in the causal predecessor graph. This is **not yet a durable wire format**. A guard can be derived without persisting a `skipped` record for every non-admitted possible producer, provided recovery can reproduce the same decision from the classifier's authoritative record, pinned definition, and occurrence identity. If a consumer is admitted, its chosen proof must be pinned with its inputs so that later history cannot alter the resolved set.

Failure to find the necessary authoritative classifier fact is **undecided**, not an implicit false label. After a crash or divergent sibling resumes, reconstruct only from the appropriate continuation cut; never use wall-clock latest or global CAS presence to decide a guard. Conflicting or unavailable proof cannot silently yield a successful join.

The exact reuse key/witness and `ActivationResolution` must include or verify the **outcome-set contract and its classification evidence**. Equal output bytes from incompatible selector contracts are not enough to authorize substitution; neither are equal names with different pinned definitions. Legacy singleton outcome decoding is retained under historical record schemas, but new resolved outcomes require a versioned canonical set representation.

No new engine disposition is justified by this design. Existing historical `skipped` / `upstream_not_activated` decoding remains for 0.5.1-era records; **new 0.6 pull admission must not mint these synthetic Activations**.

**Candidate selector and persistence closure (2026-11-12).** The
[conditional admission record-freeze protocol](conditional-admission-record-freeze.md)
specifies a focused candidate for the still-open cases: all matching
labels, successful empty sets after normal exit zero, claimed nonzero
exits, unioned selected-slot requirements, atomic admission/proof
records, canonical reuse witnesses, and mixed dynamic population
closure. The [consolidated spike PR #157](https://github.com/cordillera-labs/giwri/pull/157)
adds executable specimens. These changes are **not yet a verified
production classifier or frozen canonical record encoding**.

## 6. Reference-model evidence and limits

The `spike/conditional-eligibility-recurrence` branch extends the independent admission reference model, not the production coordinator. On 2026-11-12, the experimental workflow passed its adversarial recurrence tests, generic CAS-projection regressions, and full reference-model suite. The [graph corpus](https://github.com/cordillera-labs/giwri/blob/spike/conditional-eligibility-recurrence/spikes/admission-model/CONDITIONAL-EDGE-CASES.md) covers:

- selected / excluded / selected-and-failed across three visits;
- all eight subsets of a three-branch fan-in, including empty and full selection;
- changing selected subsets across loop iterations;
- failed classifier versus an authoritative empty set;
- reset across nested outer and inner loop visits;
- overlapping labels enabling one consumer once;
- two independent classifiers whose completion order must not change the selected join.

This validates those **fact-level** behaviors; it does **not** verify actual CLI execution, durable encoding, restart, or the complete production 0.6 classifier.

### Schema-sensitive proof obligations still open

1. **Multi-label cohort membership.** Count *each member once* when its outcome set satisfies a cohort criterion; do not count labels as independent population members. Existing spike cohort evaluation still has a scalar result alphabet.
2. **Conditional static + dynamic join.** An independently selected ordinary branch and a selected Expansion/Gather must form a finite, provably closed current-occurrence population.
3. **Crash, recovery, and divergent continuations.** Force failure before/after admission, proof persistence, terminal records, and restart; verify occurrence-qualified negative evidence survives without new phantom Activations.
4. **Terminal classification semantics.** Resolve overlapping/empty outcome selectors, claimed nonzero exits, outcome-specific slot requirements, no-match handling, and exact-reuse selector compatibility against real binary fixtures.
5. **Durable records and canonical identity.** Finalize versioned outcome-set and guard-proof encodings, CAS closure, ownership, lineage verification, and `--why` proof reconstruction.
6. **Unresolved independent-producer OR and failures.** Keep the existing conservative exclusivity and failure rules until separately demonstrated safe.

These are targeted architecture-freeze gates, **not** a reason to redesign the execution kernel or reopen pull versus push. Do not declare the persistence schema frozen merely because the reference-model suite is green.

## 7. Relationship to earlier documents

This planned-0.6 amendment **supersedes**, for consumer admission, the earlier assertions that (a) one resolved gate produces exactly one mutually exclusive named outcome, (b) two matching authored labels are a contract failure, and (c) ordinary historical optional-input resolution can be used as a substitute for conditional current-occurrence requirements.

The existing `docs/control-execution-semantics.md` producer-routed V1/0.5.1 sections and `docs/persistence-schema-freeze-requirements.md` producer-policy record shape remain **historical/implemented-contract descriptions**, not prescriptions for the proposed 0.6 control graph. All unrelated immutable-value, CAS authority, crash-preservation, input-projection, and effect-safety commitments remain in force.

Implementation and schema updates belong in the [consumer-admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md), [authored-surface schema](authored-surface-schema.md), [persistence schema-freeze checklist](persistence-schema-freeze-requirements.md), and the existing staged 0.6 domain/grammar migration work.
