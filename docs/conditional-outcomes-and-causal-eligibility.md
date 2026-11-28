# Conditional outcome sets and causal eligibility (0.6)

**Status (2026-11-13; updated 2026-11-27):** **Controlling 0.6 semantic amendment** to the consumer-declared architecture. `giwri_schema = "0.6.0"` is now the only surface this build parses and executes; the producer-routed 0.5.1 surface and its records have been removed, and nothing reads their histories. The control laws below are the implementation targets the 0.6 runtime is being brought to; where the runtime does not yet run a form, it refuses it. Terminal-classifier policies and durable record shapes are **candidate contracts pending real-binary and recovery conformance**, not frozen record bytes.

**Evidence and precedence:** [conditional reference-model corpus](https://github.com/cordillera-labs/giwri/blob/spike/conditional-eligibility-recurrence/spikes/admission-model/CONDITIONAL-EDGE-CASES.md), [PR #157](https://github.com/cordillera-labs/giwri/pull/157), and the [candidate record/conformance protocol](conditional-admission-record-freeze.md). The earlier standalone model was green on 2026-11-12; this does **not** establish that the current consolidated PR head or real-binary tests pass. This amendment controls 0.6 outcome membership, pull admission, and conditional occurrence semantics when an older plan section disagrees. The [consumer-admission implementation plan](../agent-plans/2026-11-07-consumer-declared-admission.md) continues to govern the remaining graph, loop, group, and execution work, subject to these amendments.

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

Labels are unordered; canonical serialization must sort/deduplicate them rather than use arrival order. Terminal disposition detail and source WakingResult evidence remain separate.

**Candidate terminal-classifier policy (not yet production-conformant).** The former 0.6 rule that required exactly one matching selector, rejected overlapping labels, and treated every unmatched result as failure is superseded. The [record/conformance protocol](conditional-admission-record-freeze.md) proposes one consistent settlement:

- A normal exit code 0 with all unconditionally required common slots valid may resolve with every matching exit/value label, including an **authoritative empty set** if no rule matches.
- A nonzero exit is resolved only when an explicit exit selector claims it; otherwise it is `execution_failed` **without** an outcome set. Value selectors cannot turn a nonzero exit into a resolved result.
- Invalid/missing common selector source or required output slot is `contract_failed`, not successful emptiness. Required slots are the union of common requirements and the requirements of **every** matching label. A missing selected slot invalidates the entire classification; it does not silently remove one matching label.
- A value selector reads an unconditionally required common JSON slot; it may not depend on a slot whose requirement is conditional upon its own outcome. Mixed exit/value selector families and duplicate label definitions are invalid authoring. No rule ordering arbitrates overlaps.
- A resolved classification must carry a verified selector-contract witness; exact reuse cannot be authorized by equal artifact bytes under a different selector contract.

These rules are specific enough for tests-first implementation. They are **candidate executable semantics** until validated through the real binary and preserved records, not an authorization to freeze a new TOML grammar or `ActivationResolution` encoding.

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

**Static and mapped population boundary.** A classifier fixes the eligible subset of ordinary named branches for the exact occurrence. An independently selected Expansion/Gather branch is different: its selected collection and authoritative Expansion membership freeze a finite mapped population. A join waits for the selected Gather's complete population projection (including a genuine zero-member population), as well as every selected static branch; an excluded site creates no artificial Expansion, member, or Gather fact. A failed or pending selected member cannot be replaced by a previous visit's Gather. Member identity includes the site and mapped occurrence, even when payload digests coincide.

A **cohort** counts each member occurrence at most once per criterion, even if a member carries several matching authored outcomes. Its full frozen population is the denominator, including failed/cancelled members. Criteria distinguish engine dispositions from authored labels by type: a bare name (`"yes"`) is an authored label, `{ disposition = "execution_failed" }` an engine disposition, and disposition spellings are reserved as outcome names on every Summon and cohort. A cohort's own result follows the Summon model (2026-11-26): one disposition, `resolved`, plus the **set** of every declared cohort outcome that holds. Outcomes may overlap, and when none holds the cohort resolves with an empty set, so consumers of its labels are proven excluded exactly as after a Summon's unclaimed exit 0; after a fail-fast stop the set is `{stopped}`, or empty when `"stopped"` is not declared. Coverage gaps are reported, not refused. The standalone reference model now has multi-label cohort and mixed-fan-in specimens; production graph, execution, and record conformance are not established.

**Authored form status.** The reference model's `require_if(...)` and the staged parser's `input.when` are implementation/specimen forms, **not a frozen public 0.6 spelling**. A final guarded source declaration must distinguish conditional current-occurrence requirements from ordinary historical `optional = true` and from general admission `when`.

## 5. Evidence, recovery, and identity

A consumer's `AdmissionDecision` and `ResolvedInputSet` must reconstruct:

- the exact per-scope occurrence and pinned Ritual revision;
- each conditional source and its authored selection predicate;
- the exact settled classifier fact (including lineage/continuation context) that proved label membership or non-membership;
- the resulting selected source identity and immutable value, or the explicit `Absent` backed by a negative eligibility proof;
- whether ordinary historical causal-latest lookup, rather than current-occurrence binding, was intentionally requested.

The spike stores `GuardProof { classifier, selected }` on its *consuming admission* and places that classifier fact in the causal predecessor graph. This is **not yet a durable wire format**. A guard can be derived without persisting a `skipped` record for every non-admitted possible producer, provided recovery can reproduce the same decision from the classifier's authoritative record, pinned definition, and occurrence identity. If a consumer is admitted, its chosen proof must be pinned with its inputs so that later history cannot alter the resolved set.

Failure to find the necessary authoritative classifier fact is **undecided**, not an implicit false label. After a crash or divergent sibling resumes, reconstruct only from the appropriate continuation cut; never use wall-clock latest or global CAS presence to decide a guard. Conflicting or unavailable proof cannot silently yield a successful join.

The exact reuse key/witness and `ActivationResolution` must include or verify the **outcome-set contract and its classification evidence**. Equal output bytes from incompatible selector contracts are not enough to authorize substitution; neither are equal names with different pinned definitions. Resolved outcomes use a versioned canonical set representation (`ActivationResolution` schema 4).

No new engine disposition is justified by this design. **Pull admission never mints a synthetic `skipped` Activation or an `upstream_not_activated` detail**; the producer-routed path that did has been removed, with no legacy-read support for its records.

**Candidate persistence closure.** The [conditional-admission record protocol](conditional-admission-record-freeze.md) is the controlling proposed implementation of these laws: a versioned sorted `outcomes` set on a resolved `ActivationResolution`, verified selector/reuse witnesses, a `ResolvedInputSet` with guarded selected/absent bindings and exact classifier proof, and an `AdmissionDecision` that pins that input set, consumer, occurrence, and lineage cut. Its exact canonical bytes and record ownership still require verification.

Preserving a record body in CAS is **not** admitting an authoritative fact. Admission must atomically record the `AdmissionDecision`, `Activation`, and applicable `LoopVisit` reference after preserving the complete input set; replay is idempotent or detects divergent same-key claims. Recovery must read the admitted, pinned proof within its selected continuation cut. A sibling continuation cannot borrow the proof simply because a name, visit number, or digest matches. There is no universal `skipped`/negative-eligibility record family. `giwri why` must reconstruct the actual classifier, label membership, occurrence, and selected or absent source without inventing missing history.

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

### Conformance still required before schema freeze

1. **Production classifier:** real exit/value observations, empty and overlapping labels, claimed/unclaimed nonzero exits, common and selected slot union, malformed selectors, and exact reuse based on the complete selector contract.
2. **Consumer admission:** real parser/validator/engine agreement on same-classifier atomic OR, conditional current-occurrence input proof, selected/excluded/pending/failed branches, and zero-to-many static fan-in. The staged `normalize_authored_admission` still distributes same-producer `any` into separate alternatives; this is an **implementation discrepancy**, not a competing semantic rule.
3. **Cohorts and mixed fan-in:** multi-label one-vote counting with typed dispositions, stop/completion ordering, and selected/excluded Expansion/Gather populations at zero/one/many members.
4. **Durability:** canonical versioned `ActivationResolution`, `ResolvedInputSet`, and `AdmissionDecision` bodies; preserve-before-admit CAS closure; atomic RecordRegistry crash cuts; idempotency and divergent-claim detection; selected lineage/continuation fencing; and exact substitution.
5. **End-to-end evidence:** the real `giwri` binary runs repeated visits with changing selected subsets, recovers after interruption, and `giwri why` explains admitted and proven-absent inputs from the pinned records.
6. **Independent-producer OR:** continue to refuse potentially racing, nonexclusive alternatives unless a separate deterministic admission rule is established. Failure of a classifier is never a negative proof.

The earlier reference-model regression passed for its previous head. The consolidated PR now also carries staged production modules and **red real-binary conformance targets**; they must not be described as passing until the production paths are wired and verified. These are focused architecture-freeze gates, **not** a reason to restore push routing or redesign the execution kernel.

## 7. Relationship to earlier documents

This 0.6 amendment **supersedes**, for consumer admission, the earlier assertions that (a) one resolved Summon gate produces exactly one mutually exclusive named outcome, (b) two matching authored labels are a contract failure, (c) every unmatched exit zero is a failed classification, and (d) ordinary historical optional-input resolution can substitute for a conditional current-occurrence requirement. Cohort gates follow the same model for their own result: one disposition plus a set of labels, with overlap accepted and an empty set resolving (see the [set-valued cohort amendment](../agent-plans/2026-11-26-set-valued-cohort-outcomes.md)). Set-valued **member** outcomes must still not be mistaken for multiple cohort **member occurrences**.

The producer-routed control model (producer `route`/`policy`, `RouteDecision`, `EdgeObligation`, `JoinDecision`, synthetic `skipped` Activations) is not a competing description: it was removed on 2026-11-27, and the documents that described it now point here and to the plan. All unrelated immutable-value, CAS authority, crash-preservation, input-projection, and effect-safety commitments remain in force.

Implementation and schema updates belong in the [consumer-admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md), [authored-surface schema](authored-surface-schema.md), [persistence schema-freeze checklist](persistence-schema-freeze-requirements.md), and the 0.6 domain/grammar implementation.
